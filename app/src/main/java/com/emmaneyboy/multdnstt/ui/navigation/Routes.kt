package com.emmaneyboy.multdnstt.ui.navigation

object Routes {
    const val DASHBOARD = "dashboard"
    const val CLONES = "clones"
    const val PROFILES = "profiles"
    const val RESOLVERS = "resolvers"
    const val MORE = "more"
    const val HOTSHARE = "hotshare"
    const val SPLIT = "split"
    const val DIAGNOSTICS = "diagnostics"
    const val SETTINGS = "settings"
    const val LOGS = "logs"

    val topLevel = listOf(DASHBOARD, CLONES, RESOLVERS, PROFILES, MORE)

    fun title(route: String?): String = when (route) {
        DASHBOARD -> "Cockpit"
        CLONES -> "Clones"
        PROFILES -> "Profiles"
        RESOLVERS -> "Resolvers"
        MORE -> "More"
        HOTSHARE -> "Share"
        SPLIT -> "Split tunneling"
        DIAGNOSTICS -> "Monitor"
        SETTINGS -> "Settings"
        LOGS -> "Logs"
        else -> "Cockpit"
    }
}
