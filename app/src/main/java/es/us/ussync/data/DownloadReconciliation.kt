package es.us.ussync.data

import android.content.Context
import android.net.Uri
import androidx.documentfile.provider.DocumentFile
import es.us.ussync.blackboard.EvDocument
import es.us.ussync.storage.LibraryDownloader
import es.us.ussync.storage.LibraryIndex
import es.us.ussync.storage.LibraryLayout
import es.us.ussync.storage.LibraryNames
import es.us.ussync.storage.LocalDirectoryNode
import java.time.Duration
import java.time.Instant
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock

/**
 * Time a download record is left untouched after its file disappears. Syncthing can
 * make a file vanish for a while while it moves it between devices; clearing the
 * download state immediately would queue a duplicate copy.
 */
private const val MISSING_GRACE_MS = 12 * 60 * 60 * 1000L

/**
 * Removes year prefixes, transversal groups, codes, and extra tags from subject names.
 * e.g. "202627-Inferencia Estadística-TRANSVERSAL (Grupos 986392, 986393, 986394)" -> "Inferencia Estadística"
 */
fun cleanCourseName(courseName: String): String {
    var cleaned = courseName.replace(Regex("""^\s*(\d{6}|\d{4}-\d{2}|\(\d{4}-\d{2}\))\s*[-–—:]*\s*"""), "")
    cleaned = cleaned.replace(Regex("""\s*[-–—]\s*TRANSVERSAL.*$""", RegexOption.IGNORE_CASE), "")
    cleaned = cleaned.replace(Regex("""\s*\(Grupos?.*?\)$""", RegexOption.IGNORE_CASE), "")
    cleaned = cleaned.replace(Regex("""^\s*\d{6,8}\s*[-–—:]*\s*"""), "")
    return cleaned.trim()
}

val SPANISH_STOPWORDS = setOf(
    "de", "del", "la", "las", "el", "los", "y", "e", "en", "para", "por",
    "con", "a", "o", "u", "una", "uno", "unos", "unas"
)

/**
 * Generates possible acronyms/initials for a course name.
 * e.g. "Inferencia Estadística" -> {"IE"}
 * "Geometría Local de Curvas y Superficies" -> {"GL", "GLC", "GLCS"}
 * "Ampliación de Ecuaciones Diferenciales" -> {"AED", "AE"}
 * "Funciones de Una Variable Compleja" -> {"FVC", "FV", "FUVC"}
 * "Programación Declarativa" -> {"PD"}
 * "Tecnologías Avanzadas de la Información" -> {"TAI", "TA"}
 */
fun subjectInitials(courseName: String): Set<String> {
    val cleaned = cleanCourseName(courseName)
    val words = cleaned.split(Regex("[^\\p{L}0-9]+")).filter { it.isNotBlank() }
    val significantWords = words.filter { it.lowercase() !in SPANISH_STOPWORDS }

    val results = mutableSetOf<String>()
    if (significantWords.isNotEmpty()) {
        results += significantWords.map { it.first() }.joinToString("").uppercase()
        if (significantWords.size >= 2) {
            results += significantWords.take(2).map { it.first() }.joinToString("").uppercase()
        }
        if (significantWords.size >= 3) {
            results += significantWords.take(3).map { it.first() }.joinToString("").uppercase()
        }
    }
    if (words.size > significantWords.size) {
        results += words.map { it.first() }.joinToString("").uppercase()
    }
    return results
}

internal fun normalizeForMatching(text: String): String = LibraryNames.normalize(text)

private fun courseIdOf(documentKey: String): String = documentKey.split(":").getOrElse(1) { "" }

private fun uriReadable(context: Context, uri: String): Boolean {
    val parsed = runCatching { Uri.parse(uri) }.getOrNull() ?: return false
    return runCatching {
        context.contentResolver.openInputStream(parsed)?.use { true } ?: false
    }.getOrElse {
        runCatching {
            DocumentFile.fromSingleUri(context, parsed)?.exists() == true
        }.getOrDefault(false)
    }
}

/**
 * Repairs the link between a download record and its file before deciding that a
 * document is missing.
 *
 * The stored SAF URI is not stable: moving or renaming a folder on a PC and syncing it
 * with Syncthing changes it. If the file can be found elsewhere in the library, the
 * record is updated instead of clearing the download state, so the app never downloads
 * a second copy at the old Enseñanza Virtual path.
 *
 * Returns only the keys that are genuinely absent from the library.
 */
suspend fun CatalogDao.reconcileMissingDownloads(context: Context, treeUri: String? = null): Set<String> {
    if (treeUri.isNullOrBlank()) return emptySet()
    val root = runCatching { DocumentFile.fromTreeUri(context, Uri.parse(treeUri)) }.getOrNull()
    if (root == null || !root.exists() || !root.canRead()) return emptySet()

    val latest = latestDownloadRecords()
    if (latest.isEmpty()) return emptySet()

    val dead = mutableListOf<DownloadRecordEntity>()
    for (record in latest) {
        if (uriReadable(context, record.targetUri)) {
            // Backfill metadata for records created before schema 7 so future moves
            // can be matched by name and path too. This also clears a previous
            // missing mark when the file reappears.
            if (record.filename.isBlank() || record.missingSince != null) {
                val name = runCatching {
                    DocumentFile.fromSingleUri(context, Uri.parse(record.targetUri))?.name
                }.getOrNull()
                if (!name.isNullOrBlank()) {
                    updateDownloadLink(record.id, record.targetUri, record.relativePath, name)
                }
            }
        } else {
            dead += record
        }
    }
    if (dead.isEmpty()) return emptySet()

    val index = LibraryIndex(context, treeUri) { LibraryDownloader(context).digest(it) }
    // An empty listing is treated as a transient SAF failure, never as "the user
    // deleted everything". Clearing every record would trigger a mass re-download.
    if (index.files.isEmpty()) return emptySet()

    val layout = LibraryLayout.fromSetting(setting("library_layout"))
    val documents = documents(dead.map { it.documentKey }).associateBy { it.key }
    val courseFolders = evCourses().associate { it.remoteId to it.folder }
    val claimed = mutableSetOf<String>()
    val missing = mutableSetOf<String>()
    val now = Instant.now()

    for (record in dead) {
        val remote = documents[record.documentKey]
        val folder = remote?.courseId?.let { courseFolders[it] }?.takeIf { it.isNotBlank() }
        val preferredFolder = folder
            ?: record.relativePath.substringBefore('/', "").takeIf { it.isNotBlank() }
            ?: remote?.courseName
        val expectedPath = record.relativePath.takeIf { it.isNotBlank() }
            ?: remote?.let {
                layout.relativePath(
                    EvDocument(
                        key = it.key,
                        courseName = it.courseName,
                        path = it.relativePath.split("/").filter { segment -> segment.isNotBlank() },
                        filename = it.filename,
                        revision = it.revision,
                        size = it.size,
                        availableFrom = it.availableFrom,
                        courseFolder = folder,
                    ),
                )
            }

        val found = index.findExisting(
            filename = record.filename.ifBlank { remote?.filename.orEmpty() },
            size = record.bytes.takeIf { it > 0 } ?: remote?.size,
            expectedRelativePath = expectedPath,
            preferredFolder = preferredFolder,
            sha256 = record.sha256.takeIf { it.isNotBlank() },
            excludeUris = claimed,
        )
        if (found != null) {
            updateDownloadLink(record.id, found.uri, found.relativePath, found.name)
            claimed += found.uri
        } else {
            // Do not trust a single failed lookup: Syncthing may still be moving the
            // file. Only after the grace period is the document considered deleted.
            val since = record.missingSince?.let { runCatching { Instant.parse(it) }.getOrNull() }
            val elapsed = since?.let { Duration.between(it, now).toMillis() }
            when {
                since == null -> markDownloadMissing(record.id, now.toString())
                // Unreadable timestamp: restart the grace period instead of leaving
                // the record stuck forever.
                elapsed == null -> markDownloadMissing(record.id, now.toString())
                elapsed >= MISSING_GRACE_MS -> {
                    clearDownloadState(record.documentKey)
                    missing += record.documentKey
                }
            }
        }
    }
    return missing
}

/**
 * In-memory view of the library used during a scan. It avoids showing a document as
 * pending when a copy already exists anywhere in the tree, even if the user moved it.
 */
class LocalLibraryIndex(
    context: Context,
    treeUri: String?,
    private val courseFolders: Map<String, String?>,
    private val courseNames: Map<String, String>,
    private val layout: LibraryLayout = LibraryLayout.DEFAULT,
    private val latestDownloads: Map<String, DownloadRecordEntity> = emptyMap(),
) {
    private val index = LibraryIndex(context, treeUri) { LibraryDownloader(context).digest(it) }
    private val claimedUris = mutableSetOf<String>()
    private val mutex = Mutex()

    suspend fun alreadyExists(document: EvDocument): Boolean = mutex.withLock {
        if (index.files.isEmpty()) return@withLock false
        // The file exists, but the platform published a newer revision: it is not
        // "already downloaded" for the current revision.
        val record = latestDownloads[document.key]
        if (record != null && record.remoteRevision != document.revision) return@withLock false
        val courseId = courseIdOf(document.key)
        val folder = courseFolders[courseId]?.takeIf { it.isNotBlank() }
            ?: document.courseFolder
            ?: courseNames[courseId]
            ?: document.courseName
        val located = index.findExisting(
            filename = document.filename,
            size = document.size,
            expectedRelativePath = layout.relativePath(document.copy(courseFolder = folder)),
            preferredFolder = folder,
            excludeUris = claimedUris,
        ) ?: return@withLock false
        claimedUris += located.uri
        true
    }
}

/**
 * Reconciles remote documents against existing files in the local library.
 * If the app was reinstalled/updated, files were downloaded outside the app (e.g. via Syncthing),
 * or folder names are acronyms (AED, FVC, GL, IE, PD, TAI), this links them back to avoid
 * re-downloading and marks them as EV.
 *
 * It also auto-persists detected course folders in the database so the mapping is never lost again.
 *
 * Returns the set of document keys that were matched and recognized locally.
 */
suspend fun CatalogDao.reconcileExistingLibraryFiles(
    context: Context,
    treeUri: String?,
    documents: List<EvDocument>,
    courseFolders: Map<String, String>,
    onCourseFolderDiscovered: ((courseId: String, folderName: String) -> Unit)? = null,
): Set<String> {
    if (treeUri.isNullOrBlank() || documents.isEmpty()) return emptySet()
    val downloader = LibraryDownloader(context)
    val index = LibraryIndex(context, treeUri, downloader::digest)
    if (index.root == null || index.files.isEmpty()) return emptySet()

    val layout = LibraryLayout.fromSetting(setting("library_layout"))
    val latest = latestDownloadRecords().associateBy { it.documentKey }
    val recognized = mutableSetOf<String>()
    val claimedUris = mutableSetOf<String>()
    val claimedDirs = mutableSetOf<String>()
    val now = Instant.now().toString()

    for ((courseId, courseDocs) in documents.groupBy { courseIdOf(it.key) }) {
        val customFolder = courseFolders[courseId]?.trim().orEmpty()
        val courseName = courseDocs.firstOrNull()?.courseName?.trim().orEmpty()
        val courseDir = findCourseDirectory(index, customFolder, courseName, courseDocs, claimedDirs)
        if (courseDir != null) claimedDirs += courseDir.uri

        val preferredFolder = courseDir?.name ?: customFolder.ifBlank { courseName }
        for (doc in courseDocs) {
            val record = latest[doc.key]
            val effectiveDoc = doc.copy(courseFolder = customFolder.ifBlank { courseName })
            val expectedPath = record?.relativePath?.takeIf { it.isNotBlank() }
                ?: layout.relativePath(effectiveDoc)
            val found = index.findExisting(
                filename = doc.filename,
                size = record?.bytes?.takeIf { it > 0 } ?: doc.size,
                expectedRelativePath = expectedPath,
                preferredFolder = preferredFolder,
                sha256 = record?.sha256?.takeIf { it.isNotBlank() },
                excludeUris = claimedUris,
            ) ?: continue
            claimedUris += found.uri

            // The file exists, but the platform published a newer revision. Do not
            // mark it as downloaded: repair the link so the update lands in the file
            // the user organised, and let the normal change detection queue it.
            if (record != null && record.remoteRevision != doc.revision) {
                if (record.targetUri != found.uri || record.relativePath != found.relativePath || record.missingSince != null) {
                    updateDownloadLink(record.id, found.uri, found.relativePath, found.name)
                }
                continue
            }

            // If there is no trusted baseline hash, compute it from the file we just
            // found. Otherwise a future remote update would look like a user edit.
            val hash = record?.sha256?.takeIf { it.isNotBlank() }
                ?: runCatching { downloader.digest(found.file) }.getOrDefault("")

            when {
                record == null -> recordDownload(
                    DownloadRecordEntity(
                        documentKey = doc.key,
                        remoteRevision = doc.revision,
                        targetUri = found.uri,
                        sha256 = hash,
                        bytes = found.size,
                        result = "DOWNLOADED",
                        createdAt = now,
                        relativePath = found.relativePath,
                        filename = found.name,
                    ),
                )
                // Backfill a missing baseline hash only once, and only if it worked.
                record.sha256.isBlank() && hash.isNotBlank() -> recordDownload(
                    DownloadRecordEntity(
                        documentKey = doc.key,
                        remoteRevision = doc.revision,
                        targetUri = found.uri,
                        sha256 = hash,
                        bytes = found.size,
                        result = "DOWNLOADED",
                        createdAt = now,
                        relativePath = found.relativePath,
                        filename = found.name,
                    ),
                )
                record.targetUri != found.uri || record.relativePath != found.relativePath || record.missingSince != null ->
                    updateDownloadLink(record.id, found.uri, found.relativePath, found.name)
            }
            markDownloaded(doc.key, hash, doc.revision)
            recognized += doc.key
        }

        val discoveredFolder = courseDir?.name
        if (!discoveredFolder.isNullOrBlank() && (customFolder.isBlank() || customFolder != discoveredFolder)) {
            updateCourseFolder(courseId, discoveredFolder)
            onCourseFolderDiscovered?.invoke(courseId, discoveredFolder)
        }
    }

    if (recognized.isNotEmpty()) {
        recognized.chunked(500).forEach { chunk ->
            resolveInboxByDocumentKeys(chunk, "DOWNLOADED", now)
        }
    }

    return recognized
}

private fun findCourseDirectory(
    index: LibraryIndex,
    customFolder: String,
    courseName: String,
    courseDocs: List<EvDocument>,
    claimedDirs: Set<String>,
): LocalDirectoryNode? {
    val byName = index.directories
        .filter { it.uri !in claimedDirs && directoryMatches(it.name, customFolder, courseName) }
        .sortedBy { it.depth }
    byName.firstOrNull()?.let { return it }

    // Content-based fallback: which folder contains the documents of this course?
    // It scores the proportion of files that belong to the course, not the raw count,
    // so a grouping folder such as "Grado" never wins over "Grado/Asignatura" just
    // because it contains more courses.
    val matchesByDirectory = mutableMapOf<String, Int>()
    val seen = mutableSetOf<String>()
    for (doc in courseDocs) {
        for (node in index.filesByNormalizedName[LibraryNames.normalize(doc.filename)].orEmpty()) {
            if (!seen.add(node.uri)) continue
            var path = node.parentPath
            while (true) {
                matchesByDirectory[path] = (matchesByDirectory[path] ?: 0) + 1
                if (path.isEmpty()) break
                path = path.substringBeforeLast('/', "")
            }
        }
    }
    val scored = index.directories
        .filter { it.uri !in claimedDirs }
        .mapNotNull { dir ->
            val matches = matchesByDirectory[dir.relativePath] ?: return@mapNotNull null
            if (matches <= 0) return@mapNotNull null
            val total = index.fileCountByDirectory[dir.relativePath]?.coerceAtLeast(matches) ?: matches
            val precision = matches.toDouble() / total
            // Reward both the number of matches and how specific the folder is.
            Triple(dir, matches * precision, matches)
        }
        .sortedWith(
            compareByDescending<Triple<LocalDirectoryNode, Double, Int>> { it.second }
                .thenByDescending { it.third }
                .thenBy { it.first.depth },
        )
    return scored.firstOrNull()?.first
}

private fun directoryMatches(dirName: String, customFolder: String, courseName: String): Boolean {
    val cleanCourse = cleanCourseName(courseName)
    val initials = subjectInitials(courseName)
    val normDir = LibraryNames.normalize(dirName)
    val normCustom = LibraryNames.normalize(customFolder)
    val normCourse = LibraryNames.normalize(courseName)
    val normCleanCourse = LibraryNames.normalize(cleanCourse)
    val safeCustom = if (customFolder.isNotBlank()) LibraryNames.safeName(customFolder) else ""
    val safeCourse = if (courseName.isNotBlank()) LibraryNames.safeName(courseName) else ""

    return dirName.equals(customFolder, ignoreCase = true) ||
        (safeCustom.isNotBlank() && dirName.equals(safeCustom, ignoreCase = true)) ||
        dirName.equals(courseName, ignoreCase = true) ||
        dirName.equals(cleanCourse, ignoreCase = true) ||
        (safeCourse.isNotBlank() && dirName.equals(safeCourse, ignoreCase = true)) ||
        (normCustom.isNotBlank() && normDir == normCustom) ||
        (normCleanCourse.isNotBlank() && normDir == normCleanCourse) ||
        (normCourse.isNotBlank() && normDir == normCourse) ||
        dirName.uppercase() in initials ||
        normDir.uppercase() in initials ||
        (normCustom.length >= 3 &&
            (normDir.contains(normCustom) || (normDir.length >= 3 && normCustom.contains(normDir)))) ||
        (normCleanCourse.isNotBlank() && normDir.length >= 4 &&
            (normDir.contains(normCleanCourse) || normCleanCourse.contains(normDir)))
}
