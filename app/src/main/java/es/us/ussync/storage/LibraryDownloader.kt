package es.us.ussync.storage

import android.content.ContentResolver
import android.content.Context
import android.net.Uri
import androidx.documentfile.provider.DocumentFile
import es.us.ussync.blackboard.EvDocument
import java.io.File
import java.security.MessageDigest
import java.time.LocalDateTime
import java.time.format.DateTimeFormatter

data class LocalFileState(
    val uri: String,
    val sha256: String,
    /** Path relative to the library root, used to relocate files after moves. */
    val relativePath: String = "",
    val filename: String = "",
    val bytes: Long = 0,
)

class LibraryDownloader(
    context: Context,
) {
    private val context = context.applicationContext
    private val resolver: ContentResolver = this.context.contentResolver

    fun ensureCourseFolder(treeUri: String, courseName: String) {
        val root = requireNotNull(DocumentFile.fromTreeUri(context, Uri.parse(treeUri)))
        directory(root, safeName(courseName))
    }

    /**
     * Publishes a downloaded document into the library.
     *
     *  - New documents are placed following [layout].
     *  - A document that already exists is updated **where it is**, even if the user
     *    moved or renamed its folder on another device. This is what prevents Syncthing
     *    from receiving a second copy at the old Enseñanza Virtual path.
     *  - If the local copy was edited by the user, the new remote version is stored in
     *    `Versiones/` and the edited file is preserved.
     */
    fun publish(
        treeUri: String,
        document: EvDocument,
        temporary: File,
        previous: LocalFileState?,
        layout: LibraryLayout = LibraryLayout.DEFAULT,
        /** File already located by reconciliation, when the caller knows it. */
        existing: DocumentFile? = null,
        existingRelativePath: String? = null,
    ): LocalFileState {
        val root = requireNotNull(DocumentFile.fromTreeUri(context, Uri.parse(treeUri))) {
            "La carpeta de la biblioteca ya no está disponible."
        }
        val segments = layout.folderSegments(document)
        val safeFilename = safeName(document.filename)
        val expectedRelativePath = join(segments.joinToString("/"), safeFilename)
        val receivedHash = digest(temporary)

        val previousFile = previous?.let { singleFile(it.uri) }
        val relocated = if (previous != null && previousFile == null) {
            // The stored URI no longer exists: look for the same document anywhere in
            // the tree before creating anything new.
            LibraryIndex(context, treeUri, ::digest).findExisting(
                filename = document.filename,
                size = document.size?.takeIf { it > 0 } ?: previous.bytes.takeIf { it > 0 },
                expectedRelativePath = previous.relativePath.ifBlank { expectedRelativePath },
                preferredFolder = document.courseFolder ?: document.courseName,
                sha256 = previous.sha256.takeIf { it.isNotBlank() },
            )
        } else null

        // Look for the expected folder without creating it: an existing file that was
        // moved elsewhere must not leave empty folders behind at the canonical path.
        val (expectedParent, expectedParentPath) = findDirectories(root, segments)
        var target = existing ?: previousFile ?: relocated?.file
        var targetRelativePath = existingRelativePath
            ?: relocated?.relativePath
            ?: previous?.relativePath?.takeIf { it.isNotBlank() }
        var knownPrevious = previous?.takeIf { previousFile != null || relocated != null }

        // A file with the expected name already exists but we have no record of it
        // (database restored, layout changed, or another document with the same name).
        // Treat it as user-owned: never overwrite it silently.
        if (target == null) {
            target = expectedParent?.findFile(safeFilename)?.takeIf { it.isFile }
            if (target != null) {
                targetRelativePath = join(expectedParentPath, safeFilename)
                knownPrevious = null
            }
        }

        if (target != null) {
            val currentName = target.name ?: safeFilename
            val currentRelativePath = targetRelativePath ?: expectedRelativePath
            val localHash = runCatching { digest(target) }.getOrNull()
            if (localHash == receivedHash) {
                return LocalFileState(target.uri.toString(), receivedHash, currentRelativePath, currentName, target.length())
            }
            val modifiedByUser = knownPrevious == null || localHash == null || localHash != knownPrevious.sha256
            if (modifiedByUser) {
                return copyNewVersion(
                    temporary,
                    target,
                    expectedParent ?: root,
                    currentRelativePath,
                    currentName,
                    receivedHash,
                )
            }
            // Remote revision changed and the local file is untouched: keep the file
            // exactly where the user organised it and update its content in place.
            val versions = directory(target.parentFile ?: expectedParent ?: root, "Versiones")
            copyDocument(target, versions, versionName(currentName, timestamp()))
            overwrite(temporary, target, receivedHash)
            return LocalFileState(target.uri.toString(), receivedHash, currentRelativePath, currentName, temporary.length())
        }

        val (parent, parentRelativePath) = ensureDirectories(root, segments)
        var finalName = safeFilename
        if (parent.findFile(finalName) != null) finalName = uniqueName(parent, finalName)
        val created = createDocument(temporary, parent, finalName, receivedHash)
        return created.copy(relativePath = join(parentRelativePath, created.filename))
    }

    fun findFile(treeUri: String, courseName: String, path: List<String>, filename: String): DocumentFile? {
        val root = DocumentFile.fromTreeUri(context, Uri.parse(treeUri)) ?: return null
        if (!root.exists() || !root.canRead()) return null
        var current: DocumentFile = root.findFile(safeName(courseName)) ?: return null
        for (segment in path) {
            current = current.findFile(safeName(segment)) ?: return null
        }
        val file = current.findFile(safeName(filename)) ?: return null
        return if (file.exists() && file.isFile) file else null
    }

    private fun singleFile(uri: String): DocumentFile? = runCatching {
        DocumentFile.fromSingleUri(context, Uri.parse(uri))?.takeIf { it.exists() && it.isFile }
    }.getOrNull()

    private fun findDirectories(root: DocumentFile, segments: List<String>): Pair<DocumentFile?, String> {
        var current: DocumentFile? = root
        val built = mutableListOf<String>()
        for (segment in segments) {
            val safe = LibraryNames.sanitizeSegment(segment)
            if (safe.isBlank()) continue
            current = current?.findFile(safe)?.takeIf { it.isDirectory } ?: return null to ""
            built += safe
        }
        return current to built.joinToString("/")
    }

    private fun ensureDirectories(root: DocumentFile, segments: List<String>): Pair<DocumentFile, String> {
        var current = root
        val built = mutableListOf<String>()
        for (segment in segments) {
            val safe = LibraryNames.sanitizeSegment(segment)
            if (safe.isBlank()) continue
            current = directory(current, safe)
            built += safe
        }
        return current to built.joinToString("/")
    }

    private fun directory(parent: DocumentFile, name: String): DocumentFile =
        parent.findFile(name)?.takeIf { it.isDirectory } ?: requireNotNull(parent.createDirectory(name)) {
            "No se pudo crear la carpeta $name."
        }

    private fun createDocument(source: File, parent: DocumentFile, name: String, hash: String): LocalFileState {
        val target = requireNotNull(parent.createFile("application/octet-stream", name)) {
            "No se pudo crear el archivo $name."
        }
        resolver.openOutputStream(target.uri, "w")!!.use { out -> source.inputStream().use { it.copyTo(out, 128 * 1024) } }
        check(digest(target) == hash) { "No se pudo verificar la copia publicada." }
        return LocalFileState(
            uri = target.uri.toString(),
            sha256 = hash,
            filename = target.name ?: name,
            bytes = source.length(),
        )
    }

    private fun copyNewVersion(
        source: File,
        existing: DocumentFile,
        fallbackParent: DocumentFile,
        existingRelativePath: String,
        existingName: String,
        hash: String,
    ): LocalFileState {
        val parent = existing.parentFile ?: fallbackParent
        val versions = directory(parent, "Versiones")
        val versionsRelativePath = join(existingRelativePath.substringBeforeLast('/', ""), "Versiones")
        val created = createDocument(source, versions, versionName(existingName, timestamp()), hash)
        return created.copy(relativePath = join(versionsRelativePath, created.filename))
    }

    private fun overwrite(source: File, target: DocumentFile, hash: String) {
        resolver.openOutputStream(target.uri, "w")!!.use { out ->
            source.inputStream().use { it.copyTo(out, 128 * 1024) }
        }
        check(digest(target) == hash) { "No se pudo verificar el archivo actualizado." }
    }

    private fun copyDocument(source: DocumentFile, parent: DocumentFile, name: String) {
        val target = requireNotNull(parent.createFile("application/octet-stream", name))
        resolver.openOutputStream(target.uri, "w")!!.use { out ->
            resolver.openInputStream(source.uri)!!.use { it.copyTo(out, 128 * 1024) }
        }
        check(digest(source) == digest(target)) { "No se pudo verificar la copia de seguridad. Se conserva el original." }
    }

    private fun uniqueName(parent: DocumentFile, name: String): String {
        val dot = name.lastIndexOf('.')
        val base = if (dot > 0) name.substring(0, dot) else name
        val extension = if (dot > 0) name.substring(dot) else ""
        for (index in 2..999) {
            val candidate = "$base ($index)$extension"
            if (parent.findFile(candidate) == null) return candidate
        }
        return "$base (${System.currentTimeMillis()})$extension"
    }

    private fun timestamp(): String = LocalDateTime.now().format(DateTimeFormatter.ofPattern("yyyy-MM-dd HHmmss"))

    private fun versionName(name: String, suffix: String): String {
        val dot = name.lastIndexOf('.')
        return if (dot > 0) "${name.substring(0, dot)} [$suffix].${name.substring(dot + 1)}" else "$name [$suffix]"
    }

    private fun join(parent: String, name: String): String =
        if (parent.isBlank()) name else "$parent/$name"

    fun digest(file: DocumentFile): String = resolver.openInputStream(file.uri)!!.use { input ->
        val hash = MessageDigest.getInstance("SHA-256")
        val buffer = ByteArray(128 * 1024)
        while (true) { val read = input.read(buffer); if (read < 0) break; hash.update(buffer, 0, read) }
        hash.digest().joinToString("") { "%02x".format(it) }
    }

    companion object {
        fun safeName(name: String) = LibraryNames.safeName(name)

        fun digest(file: File): String = file.inputStream().use { input ->
            val hash = MessageDigest.getInstance("SHA-256")
            val buffer = ByteArray(128 * 1024)
            while (true) { val read = input.read(buffer); if (read < 0) break; hash.update(buffer, 0, read) }
            hash.digest().joinToString("") { "%02x".format(it) }
        }
    }
}
