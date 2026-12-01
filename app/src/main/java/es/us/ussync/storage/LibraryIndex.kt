package es.us.ussync.storage

import android.content.Context
import android.net.Uri
import androidx.documentfile.provider.DocumentFile

internal data class LocalFileNode(
    val file: DocumentFile,
    val relativePath: String,
    val name: String,
    val normalizedName: String,
    val size: Long,
    val extension: String,
) {
    val uri: String get() = file.uri.toString()
    val parentPath: String get() = relativePath.substringBeforeLast('/', "")
}

internal data class LocalDirectoryNode(
    val file: DocumentFile,
    val relativePath: String,
    val name: String,
) {
    val uri: String get() = file.uri.toString()
    val depth: Int get() = if (relativePath.isBlank()) 0 else relativePath.count { it == '/' } + 1
}

/**
 * Read-only snapshot of the local library. It is built once per scan, so matching a
 * document never walks the tree again.
 *
 * Files inside hidden folders, `.stversions`, `Versiones` and Syncthing temporary or
 * conflict files are ignored: they are backups, not the document the user expects to
 * keep updated.
 */
internal class LibraryIndex(
    context: Context,
    treeUri: String?,
    private val hashFile: (DocumentFile) -> String = { "" },
) {
    val root: DocumentFile?
    val files: List<LocalFileNode>
    val directories: List<LocalDirectoryNode>
    /** Files grouped by accent/punctuation-insensitive name. */
    val filesByNormalizedName: Map<String, List<LocalFileNode>>
    /** Number of files under each directory (including its subdirectories). */
    val fileCountByDirectory: Map<String, Int>

    init {
        val tree = treeUri
            ?.takeIf { it.isNotBlank() }
            ?.let { runCatching { DocumentFile.fromTreeUri(context, Uri.parse(it)) }.getOrNull() }
        if (tree == null || !tree.exists() || !tree.canRead()) {
            root = null
            files = emptyList()
            directories = emptyList()
            filesByNormalizedName = emptyMap()
            fileCountByDirectory = emptyMap()
        } else {
            val foundFiles = mutableListOf<LocalFileNode>()
            val foundDirectories = mutableListOf<LocalDirectoryNode>()
            scan(tree, "", foundFiles, foundDirectories, 0)
            root = tree
            files = foundFiles
            directories = foundDirectories

            val byName = mutableMapOf<String, MutableList<LocalFileNode>>()
            val counts = mutableMapOf<String, Int>()
            for (node in foundFiles) {
                byName.getOrPut(node.normalizedName) { mutableListOf() } += node
                var path = node.parentPath
                while (true) {
                    counts[path] = (counts[path] ?: 0) + 1
                    if (path.isEmpty()) break
                    path = path.substringBeforeLast('/', "")
                }
            }
            filesByNormalizedName = byName.mapValues { it.value.toList() }
            fileCountByDirectory = counts
        }
    }

    /**
     * Finds an existing local copy of a document, in order of confidence:
     *
     *  1. exact path relative to the library root
     *  2. same file name (with or without accents/punctuation)
     *  3. same size and extension, when the user renamed the file
     *  4. same SHA-256, when a size check is not enough
     *
     * Ambiguous matches return null on purpose: re-downloading is preferable to
     * overwriting an unrelated file with the same name.
     */
    fun findExisting(
        filename: String,
        size: Long?,
        expectedRelativePath: String? = null,
        preferredFolder: String? = null,
        sha256: String? = null,
        excludeUris: Set<String> = emptySet(),
    ): LocalFileNode? {
        if (filename.isBlank() || files.isEmpty()) return null
        val available = files.filter { it.uri !in excludeUris }
        if (available.isEmpty()) return null

        if (!expectedRelativePath.isNullOrBlank()) {
            available.firstOrNull { it.relativePath.equals(expectedRelativePath, ignoreCase = true) }
                ?.let { return it }
        }

        val safeName = LibraryNames.safeName(filename)
        val normalized = LibraryNames.normalize(filename)
        val normalizedSafe = LibraryNames.normalize(safeName)
        val byName = available.filter {
            it.name.equals(filename, ignoreCase = true) ||
                it.name.equals(safeName, ignoreCase = true) ||
                it.normalizedName == normalized ||
                it.normalizedName == normalizedSafe
        }
        pick(byName, size, preferredFolder, sha256)?.let { return it }

        val extension = filename.substringAfterLast('.', "").trim().lowercase()
        if (size != null && size > 0) {
            var bySize = available.filter { it.size == size }
            if (extension.isNotBlank()) bySize = bySize.filter { it.extension == extension }
            val verified = if (sha256.isNullOrBlank()) bySize else bySize.filter {
                runCatching { hashFile(it.file) }.getOrNull() == sha256
            }
            if (verified.size == 1) return verified.first()
            val inFolder = preferredCandidates(verified, preferredFolder)
            if (inFolder.size == 1) return inFolder.first()
            if (verified.size == 1) return verified.first()
        }

        if (!sha256.isNullOrBlank()) {
            val candidates = available
                .filter { size == null || size <= 0 || it.size == size }
                .take(MAX_HASH_CANDIDATES)
            candidates.firstOrNull {
                runCatching { hashFile(it.file) }.getOrNull() == sha256
            }?.let { return it }
        }

        return null
    }

    private fun pick(
        candidates: List<LocalFileNode>,
        size: Long?,
        preferredFolder: String?,
        sha256: String?,
    ): LocalFileNode? {
        if (candidates.isEmpty()) return null
        var pool = candidates
        if (size != null && size > 0) {
            val sameSize = pool.filter { it.size == size }
            if (sameSize.size == 1) return sameSize.first()
            if (sameSize.isNotEmpty()) pool = sameSize
        }
        val inFolder = preferredCandidates(pool, preferredFolder)
        if (inFolder.size == 1) return inFolder.first()
        if (inFolder.isNotEmpty()) pool = inFolder
        if (!sha256.isNullOrBlank() && pool.size > 1) {
            pool.take(MAX_HASH_CANDIDATES).firstOrNull {
                runCatching { hashFile(it.file) }.getOrNull() == sha256
            }?.let { return it }
        }
        return pool.singleOrNull()
    }

    private fun preferredCandidates(
        pool: List<LocalFileNode>,
        preferredFolder: String?,
    ): List<LocalFileNode> {
        val folder = LibraryNames.normalize(preferredFolder.orEmpty())
        if (folder.isBlank()) return emptyList()
        return pool.filter { node ->
            node.relativePath.split('/').any { LibraryNames.normalize(it) == folder }
        }
    }

    private fun scan(
        directory: DocumentFile,
        relativePath: String,
        foundFiles: MutableList<LocalFileNode>,
        foundDirectories: MutableList<LocalDirectoryNode>,
        depth: Int,
    ) {
        if (depth > MAX_DEPTH) return
        val children = runCatching { directory.listFiles() }.getOrNull() ?: return
        for (child in children) {
            val name = child.name ?: continue
            val childPath = if (relativePath.isBlank()) name else "$relativePath/$name"
            if (child.isDirectory) {
                if (isIgnoredDirectory(name)) continue
                foundDirectories += LocalDirectoryNode(child, childPath, name)
                scan(child, childPath, foundFiles, foundDirectories, depth + 1)
            } else {
                if (isIgnoredFile(name)) continue
                foundFiles += LocalFileNode(
                    file = child,
                    relativePath = childPath,
                    name = name,
                    normalizedName = LibraryNames.normalize(name),
                    size = runCatching { child.length() }.getOrDefault(0),
                    extension = name.substringAfterLast('.', "").trim().lowercase(),
                )
            }
        }
    }

    private companion object {
        const val MAX_DEPTH = 24
        const val MAX_HASH_CANDIDATES = 24

        fun isIgnoredDirectory(name: String): Boolean =
            name.startsWith(".") ||
                name.equals("Versiones", ignoreCase = true) ||
                name.startsWith("~syncthing", ignoreCase = true)

        fun isIgnoredFile(name: String): Boolean =
            name.startsWith(".") ||
                name.startsWith("~syncthing", ignoreCase = true) ||
                name.endsWith(".tmp", ignoreCase = true) ||
                name.endsWith(".part", ignoreCase = true) ||
                name.contains(".sync-conflict-", ignoreCase = true)
    }
}
