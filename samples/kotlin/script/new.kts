#!/usr/bin/env kotlin

import java.io.File

val root = File(args.firstOrNull() ?: ".")
val sources = root.walk().filter { it.isFile && it.extension == "kts" }.toList()
val report = """
    |Found ${sources.size} Kotlin scripts
    |under ${root.canonicalPath}
""".trimMargin()
println(report)
