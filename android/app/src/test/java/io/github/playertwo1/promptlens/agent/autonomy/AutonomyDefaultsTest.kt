package io.github.playertwo1.promptlens.agent.autonomy

import org.junit.Test

class AutonomyDefaultsTest {
    @Test
    fun withoutPreferenceTheDefaultIsSupervisedAndProjectlessSessionsNeverGetOne() {
        val defaults = AutonomyDefaults(MemoryStore())
        assertEquals(AutonomyMode.Supervised, defaults.defaultFor(ACCOUNT_A, PROJECT))
        assertEquals(AutonomyMode.Supervised, defaults.defaultFor(ACCOUNT_A, null))
        assertEquals(AutonomyMode.Supervised, defaults.defaultFor(ACCOUNT_A, " "))
    }

    @Test
    fun defaultIsKeptPerAccountAndStableProjectId() {
        val defaults = AutonomyDefaults(MemoryStore())
        defaults.setDefault(ACCOUNT_A, "atlas", AutonomyMode.Advanced)
        defaults.setDefault(ACCOUNT_A, "zeta", AutonomyMode.Moderate)
        assertEquals(AutonomyMode.Advanced, defaults.defaultFor(ACCOUNT_A, "atlas"))
        assertEquals(AutonomyMode.Moderate, defaults.defaultFor(ACCOUNT_A, "zeta"))
        assertEquals(AutonomyMode.Supervised, defaults.defaultFor(ACCOUNT_A, "outro"))
    }

    @Test
    fun twoAccountsDoNotShareADefault() {
        val defaults = AutonomyDefaults(MemoryStore())
        defaults.setDefault(ACCOUNT_A, "atlas", AutonomyMode.Advanced)
        assertEquals(AutonomyMode.Supervised, defaults.defaultFor(ACCOUNT_B, "atlas"))
        defaults.setDefault(ACCOUNT_B, "atlas", AutonomyMode.Moderate)
        assertEquals(AutonomyMode.Advanced, defaults.defaultFor(ACCOUNT_A, "atlas"))
        assertEquals(AutonomyMode.Moderate, defaults.defaultFor(ACCOUNT_B, "atlas"))
    }

    @Test
    fun corruptedValueFallsBackToSupervised() {
        val store = MemoryStore()
        val defaults = AutonomyDefaults(store)
        defaults.setDefault(ACCOUNT_A, "atlas", AutonomyMode.Advanced)
        store.values.keys.toList().forEach { store.values[it] = "avancadissimo\u0000" }
        assertEquals(AutonomyMode.Supervised, defaults.defaultFor(ACCOUNT_A, "atlas"))
    }

    @Test
    fun disconnectingAnAccountErasesOnlyItsDefaults() {
        val store = MemoryStore()
        val defaults = AutonomyDefaults(store)
        defaults.setDefault(ACCOUNT_A, "atlas", AutonomyMode.Advanced)
        defaults.setDefault(ACCOUNT_A, "zeta", AutonomyMode.Moderate)
        defaults.setDefault(ACCOUNT_B, "atlas", AutonomyMode.Advanced)

        defaults.forgetAccount(ACCOUNT_A)

        assertEquals(AutonomyMode.Supervised, defaults.defaultFor(ACCOUNT_A, "atlas"))
        assertEquals(AutonomyMode.Supervised, defaults.defaultFor(ACCOUNT_A, "zeta"))
        assertEquals(AutonomyMode.Advanced, defaults.defaultFor(ACCOUNT_B, "atlas"))
        assertEquals(1, store.values.size)
    }

    @Test
    fun theDefaultStoresOnlyTheModeName() {
        val store = MemoryStore()
        AutonomyDefaults(store).setDefault(ACCOUNT_A, "atlas", AutonomyMode.Moderate)
        assertEquals(listOf("moderate"), store.values.values.toList())
    }
}
