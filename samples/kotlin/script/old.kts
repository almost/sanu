#!/usr/bin/env kotlin

import java.io.File

val root = File(args.firstOrNull() ?: ".")
val sources = root.walk().filter { it.isFile && it.extension == "kt" }.toList()
val report = """
    |Found ${sources.size} Kotlin files
    |under ${root.absolutePath}
""".trimMargin()
println(report)
