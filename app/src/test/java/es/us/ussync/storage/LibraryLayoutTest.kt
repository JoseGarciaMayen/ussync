package es.us.ussync.storage

import es.us.ussync.blackboard.EvDocument
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class LibraryLayoutTest {

    private val document = EvDocument(
        key = "ev:100:200:300",
        courseName = "202627-Inferencia Estadística",
        courseFolder = "Inferencia Estadística",
        path = listOf("Tema 1", "Apuntes"),
        filename = "Ejercicios.pdf",
        revision = "1",
        size = 1024,
    )

    private fun path(template: String, doc: EvDocument = document): String =
        LibraryLayout.fromSetting(template).relativePath(doc)

    @Test
    fun defaultLayoutKeepsCourseAndRemoteFolders() {
        assertEquals(
            "Inferencia Estadística/Tema 1/Apuntes/Ejercicios.pdf",
            path(LibraryLayout.DEFAULT_TEMPLATE),
        )
    }

    @Test
    fun flatLayoutLeavesOnlyTheSubjectFolder() {
        assertEquals("Inferencia Estadística/Ejercicios.pdf", path("{asignatura}"))
    }

    @Test
    fun academicYearIsExtractedFromCompactCourseName() {
        assertEquals(
            "2026-27/Inferencia Estadística/Tema 1/Apuntes/Ejercicios.pdf",
            path("{curso}/{asignatura}/{ruta}"),
        )
    }

    @Test
    fun academicYearIsExtractedFromRange() {
        val ranged = document.copy(courseName = "2024-2025 Cálculo Infinitesimal")
        assertEquals("2024-25", LibraryLayout.academicYear(ranged.courseName))
    }

    @Test
    fun subjectCodeIsNotMistakenForAcademicYear() {
        val coded = document.copy(courseName = "1050012 - FISICA GENERAL", courseFolder = "Física")
        assertEquals("", LibraryLayout.academicYear(coded.courseName))
        assertEquals("Física/Ejercicios.pdf", path("{curso}/{asignatura}", coded))
    }

    @Test
    fun firstRemoteLevelCanBeSelected() {
        assertEquals(
            "Inferencia Estadística/Tema 1/Ejercicios.pdf",
            path("{asignatura}/{ruta:1}"),
        )
        assertEquals(
            "Inferencia Estadística/Tema 1/Ejercicios.pdf",
            path("{asignatura}/{ruta1}"),
        )
    }

    @Test
    fun extensionCanGroupFilesByType() {
        assertEquals("Inferencia Estadística/pdf/Ejercicios.pdf", path("{asignatura}/{extension}"))
    }

    @Test
    fun originIsReadFromTheDocumentKey() {
        assertEquals("EV/Inferencia Estadística/Ejercicios.pdf", path("{origen}/{asignatura}"))
        val sevius = document.copy(key = "sevius:100:programa:2024")
        assertEquals("SEVIUS/Inferencia Estadística/Ejercicios.pdf", path("{origen}/{asignatura}", sevius))
    }

    @Test
    fun unsafeSegmentsAreSanitizedAndEmptyLevelsDropped() {
        val unsafe = document.copy(
            courseFolder = "Cálculo/Análisis: I*",
            path = listOf("..", "Tema 1"),
        )
        assertEquals(
            "Cálculo-Análisis- I-/Tema 1/Ejercicios.pdf",
            path("{asignatura}/{ruta}", unsafe),
        )
    }

    @Test
    fun unknownTokensAreIgnored() {
        assertEquals(
            "Inferencia Estadística/Ejercicios.pdf",
            path("{asignatua}/{asignatura}"),
        )
    }

    @Test
    fun previewUsesTheSampleDocument() {
        assertTrue(LibraryLayout.preview("{asignatura}").startsWith("Inferencia Estadística/"))
        assertTrue(LibraryLayout.preview("{asignatura}").endsWith("Ejercicios.pdf"))
    }

    @Test
    fun namesAreNormalizedWithoutAccentsOrPunctuation() {
        assertEquals("fisicageneral", LibraryNames.normalize("Física General"))
        assertEquals("tema1ejercicios2024pdf", LibraryNames.normalize("Tema 1: Ejercicios [2024].pdf"))
        assertEquals("Cálculo-Análisis- I-", LibraryNames.sanitizeSegment(" Cálculo/Análisis: I* "))
    }
}
