package es.us.ussync.storage

import java.text.Normalizer

/**
 * Pure helpers shared by layout, downloader and reconciliation. Kept free of Android
 * types so the folder structure rules can be unit-tested on the JVM.
 */
object LibraryNames {
    private val ILLEGAL = Regex("[\\\\/:*?\"<>|]")
    private val COMBINING = Regex("\\p{InCombiningDiacriticalMarks}+")

    /** Removes accents, punctuation and case so two file names can be compared safely. */
    fun normalize(text: String): String {
        val decomposed = Normalizer.normalize(text, Normalizer.Form.NFD)
        return decomposed.replace(COMBINING, "")
            .lowercase()
            .replace(Regex("[^a-z0-9]"), "")
    }

    /**
     * Makes a name safe for SAF and for Syncthing on every platform. The previous
     * implementation is preserved byte for byte so existing file names do not change.
     */
    fun safeName(name: String): String =
        name.replace(ILLEGAL, "-").take(120).ifBlank { "Sin título" }

    /**
     * Sanitizes one folder segment. Unlike [safeName] it can return an empty string so
     * a template that resolves to an empty value (for example `{curso}` in a course
     * without an academic year) simply omits that level instead of creating a folder
     * called "Sin título".
     */
    fun sanitizeSegment(segment: String): String {
        val clean = segment.trim()
            .replace(ILLEGAL, "-")
            .trim()
            .trimEnd(' ', '.')
        // Hidden folders are not indexed (and therefore not reconciled). A template
        // must never place the library inside one by accident.
        val visible = clean.trimStart('.')
        if (visible.isBlank() || visible == "." || visible == "..") return ""
        return visible.take(120).ifBlank { "" }
    }
}
