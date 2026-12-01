package es.us.ussync.storage

import es.us.ussync.blackboard.EvDocument

/**
 * User-defined folder layout for the local library.
 *
 * A template is a slash-separated list of levels. Each level can mix literal text and
 * tokens. The file name is always appended after the resolved levels, so it is not part
 * of the template.
 *
 * Supported tokens:
 *  - `{asignatura}`: folder of the subject (custom name or course name)
 *  - `{curso}`: academic year detected in the course name (`202627` -> `2026-27`)
 *  - `{ruta}`: full folder path published in Enseñanza Virtual
 *  - `{ruta:1}`, `{ruta1}`: only the first N levels of that path
 *  - `{extension}`: file extension, for grouping by type
 *  - `{origen}` / `{fuente}`: `EV` or `SEVIUS`
 *
 * Empty values are dropped, and every level is sanitized for SAF and Syncthing. This
 * makes templates safe to try: a missing year never creates a "Sin título" folder.
 */
class LibraryLayout private constructor(val template: String) {

    fun folderSegments(document: EvDocument): List<String> = folderSegments(
        template = template,
        courseFolder = document.courseFolder ?: document.courseName,
        courseName = document.courseName,
        key = document.key,
        remotePath = document.path,
        filename = document.filename,
    )

    fun relativePath(document: EvDocument): String {
        val name = LibraryNames.safeName(document.filename)
        return (folderSegments(document) + name).joinToString("/")
    }

    fun describe(): String = template

    companion object {
        const val DEFAULT_TEMPLATE = "{asignatura}/{ruta}"

        val DEFAULT = LibraryLayout(DEFAULT_TEMPLATE)

        /** Ordered presets shown in Ajustes. The first one reproduces the old behaviour. */
        val PRESETS: List<Pair<String, String>> = listOf(
            DEFAULT_TEMPLATE to "Asignatura / carpetas de EV",
            "{asignatura}" to "Asignatura (sin subcarpetas)",
            "{curso}/{asignatura}/{ruta}" to "Curso / asignatura / carpetas",
            "{asignatura}/{extension}" to "Asignatura / tipo de archivo",
        )

        val TOKENS: List<Pair<String, String>> = listOf(
            "{asignatura}" to "Asignatura",
            "{curso}" to "Año académico",
            "{ruta}" to "Carpetas de EV",
            "{ruta:1}" to "Primer nivel de EV",
            "{extension}" to "Extensión",
            "{origen}" to "Origen (EV/SEVIUS)",
        )

        fun fromSetting(value: String?): LibraryLayout {
            val template = value?.trim().orEmpty()
            return LibraryLayout(template.ifBlank { DEFAULT_TEMPLATE })
        }

        fun folderSegments(
            template: String,
            courseFolder: String,
            courseName: String,
            key: String,
            remotePath: List<String>,
            filename: String,
        ): List<String> {
            val safePath = remotePath
                .map { LibraryNames.sanitizeSegment(it) }
                .filter { it.isNotBlank() }
            val extension = filename.substringAfterLast('.', "")
                .trim()
                .lowercase()
                .filter { it.isLetterOrDigit() }
            val source = key.substringBefore(':').uppercase().ifBlank { "" }

            var resolved = template
            // Specific path levels must be replaced before the full `{ruta}` token.
            resolved = Regex("""\{ruta\s*:\s*(\d+)\}""", RegexOption.IGNORE_CASE).replace(resolved) { match ->
                val levels = match.groupValues.getOrNull(1)?.toIntOrNull() ?: 0
                safePath.take(levels.coerceAtLeast(0)).joinToString("/")
            }
            resolved = Regex("""\{ruta(\d+)\}""", RegexOption.IGNORE_CASE).replace(resolved) { match ->
                val levels = match.groupValues.getOrNull(1)?.toIntOrNull() ?: 0
                safePath.take(levels.coerceAtLeast(0)).joinToString("/")
            }
            resolved = resolved.replace("{ruta}", safePath.joinToString("/"), ignoreCase = true)
            resolved = resolved.replace(
                "{asignatura}",
                LibraryNames.sanitizeSegment(courseFolder.ifBlank { courseName }),
                ignoreCase = true,
            )
            resolved = resolved.replace("{curso}", academicYear(courseName), ignoreCase = true)
            resolved = resolved.replace("{extension}", extension, ignoreCase = true)
            resolved = resolved.replace("{origen}", source, ignoreCase = true)
            resolved = resolved.replace("{fuente}", source, ignoreCase = true)
            // Unknown tokens are ignored instead of leaking braces into real folder names.
            resolved = resolved.replace(Regex("""\{[^}]*}"""), "")

            return resolved
                .split('/', '\\', '\n')
                .map { LibraryNames.sanitizeSegment(it) }
                .filter { it.isNotBlank() }
                .take(12)
        }

        /**
         * Extracts the academic year from names such as `202627-Inferencia`,
         * `2024-2025 Cálculo` or `2024-25`. Subject codes like `1050012` are not
         * mistaken for years because the first four digits must be 20xx.
         */
        fun academicYear(courseName: String): String {
            val range = Regex("""^\s*(20\d{2})\s*[-–—/]\s*(\d{2,4})(?=\D|$)""").find(courseName)
            if (range != null) {
                val first = range.groupValues[1]
                val second = range.groupValues[2].takeLast(2)
                return "$first-$second"
            }
            val compact = Regex("""^\s*(20\d{2})(\d{2})(?=\D|$)""").find(courseName)
            if (compact != null) return "${compact.groupValues[1]}-${compact.groupValues[2]}"
            return ""
        }

        /** Example used by the preview in Ajustes. */
        fun preview(template: String): String {
            val sample = EvDocument(
                key = "ev:1:2:3",
                courseName = "202627-Inferencia Estadística",
                courseFolder = "Inferencia Estadística",
                path = listOf("Tema 1", "Apuntes"),
                filename = "Ejercicios.pdf",
                revision = null,
                size = null,
            )
            return LibraryLayout(template).relativePath(sample)
        }
    }
}
