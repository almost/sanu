# C# formatter against CSharpier

Made by `bin/format-compare csharp`. CSharpier 1.4.2, widths 40, 80, 100.
Diffs are in `crates/format/reports/diffs/` (not committed). The reference set at width 100 compares with CSharpier's own expected files, every other pair with a live CSharpier run.

Comparable pairs have output from both tools. Refusals can overlap. Non-UTF-8 inputs count in the full set and are skipped on the CSharpier side.

The width audit uses Ruff's display columns. It records overlong tokens and protected text, including directive headers and regions with formatting turned off. Unknown cases count as breakable. The width gate checks real code at 40 and 80. All overlong lines and their output byte spans are in `diffs/width.tsv`.

| set | width | full set | comparable | identical | full rate | comparable rate | formatting twice changes | Šanû refusals | CSharpier refusals | non-UTF-8 | panics | overlong lines (files), ours | theirs | unresolved width, ours | meaning check fails |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| reference | 40 | 210 | 184 | 115 | 54.8% | 62.5% | 0 | 21 | 4 | 1 | 0 | 506 (53) | 1274 (95) | 6 | 0 |
| reference | 80 | 210 | 184 | 156 | 74.3% | 84.8% | 0 | 21 | 4 | 1 | 0 | 47 (19) | 130 (36) | 0 | 0 |
| reference | 100 | 210 | 188 | 177 | 84.3% | 94.1% | 0 | 21 | 0 | 1 | 0 | 39 (16) | 39 (16) | 21 | 0 |
| edge | 40 | 36 | 32 | 24 | 66.7% | 75.0% | 0 | 4 | 1 | 0 | 0 | 5 (4) | 14 (8) | 0 | 0 |
| edge | 80 | 36 | 32 | 29 | 80.6% | 90.6% | 0 | 4 | 1 | 0 | 0 | 3 (2) | 4 (3) | 0 | 0 |
| edge | 100 | 36 | 32 | 31 | 86.1% | 96.9% | 0 | 4 | 1 | 0 | 0 | 3 (2) | 3 (2) | 0 | 0 |
| real | 40 | 126 | 99 | 0 | 0.0% | 0.0% | 0 | 26 | 2 | 0 | 0 | 5190 (100) | 31452 (124) | 0 | 0 |
| real | 80 | 126 | 99 | 23 | 18.3% | 23.2% | 0 | 26 | 2 | 0 | 0 | 2018 (83) | 5077 (113) | 0 | 0 |
| real | 100 | 126 | 99 | 85 | 67.5% | 85.9% | 0 | 26 | 2 | 0 | 0 | 1491 (79) | 2890 (102) | 487 | 0 |

## Differences

### reference, width 40

69 files differ. Closest first; the diff of each is `diffs/reference-40/`.

- `AttributeListNewLines` has 1 changed lines.
- `Comments_RemoveLinesAfterDocumentation` has 1 changed lines.
- `ElseStatements` has 2 changed lines.
- `UnsafeStatements` has 2 changed lines.
- `AssignmentExpressions` has 3 changed lines.
- `AwaitExpressions` has 3 changed lines.
- `ImplicitElementAccesses` has 3 changed lines.
- `ImplicitStackAllocArrayCreationExpressions` has 3 changed lines.
- `InterfaceDeclarations` has 3 changed lines.
- `LocalFunctionStatements` has 3 changed lines.
- `MemberChain_Comments` has 3 changed lines.
- `ReturnStatements` has 3 changed lines.
- `UsingDirectives` has 3 changed lines.
- `UsingDirectives_CSharpierIgnore7` has 3 changed lines.
- `UsingDirectives_DirectiveGroupLast` has 3 changed lines.
- `WhileStatements` has 3 changed lines.
- `Directives_Regions` has 4 changed lines.
- `MemberChain_ArraysConsistent` has 4 changed lines.
- `RawStringLiterals_TrimExtra` has 4 changed lines.
- `ThrowExpressions` has 4 changed lines.
- `UsingDirectives_CSharpierIgnore6` has 4 changed lines.
- `MemberChain_PropertiesConsistent` has 5 changed lines.
- `ArrayCreationExpressions` has 7 changed lines.
- `IndexerDeclarations` has 7 changed lines.
- `StackAllocArrayCreationExpressions` has 7 changed lines.
- `UsingStatements` has 7 changed lines.
- `CSharpierIgnore` has 8 changed lines.
- `ParenthesizedVariableDesignations` has 8 changed lines.
- `RawStringLiterals_MovesIndent` has 8 changed lines.
- `UsingDirectives_CSharpierIgnore4` has 8 changed lines.
- `AnonymousObjectCreationExpressions` has 9 changed lines.
- `Directives_AddAndRemoveLines` has 9 changed lines.
- `ListPatterns` has 9 changed lines.
- `TupleExpressions` has 9 changed lines.
- `OperatorDeclarations` has 10 changed lines.
- `StructDeclarations` has 10 changed lines.
- `ForStatements` has 12 changed lines.
- `SwitchStatements` has 12 changed lines.
- `RawStringLiterals` has 13 changed lines.
- `ImplicitArrayCreationExpressions` has 16 changed lines.
- and 29 more

### reference, width 80

28 files differ. Closest first; the diff of each is `diffs/reference-80/`.

- `AttributeListNewLines` has 1 changed lines.
- `Comments_RemoveLinesAfterDocumentation` has 1 changed lines.
- `ConditionalExpressions` has 2 changed lines.
- `Directives_Regions` has 3 changed lines.
- `InterpolatedStringExpressions` has 3 changed lines.
- `MemberChain_PropertiesConsistent` has 3 changed lines.
- `MemberChains` has 3 changed lines.
- `ObnoxiousEdgeCases` has 3 changed lines.
- `UsingDirectives_CSharpierIgnore7` has 3 changed lines.
- `CSharpierIgnore` has 4 changed lines.
- `FixedStatements` has 4 changed lines.
- `RawStringLiterals_TrimExtra` has 4 changed lines.
- `TypeArgumentLists` has 4 changed lines.
- `UsingDirectives_CSharpierIgnore6` has 4 changed lines.
- `CoalesceExpressions` has 6 changed lines.
- `RawStringLiterals_MovesIndent` has 8 changed lines.
- `UsingDirectives_CSharpierIgnore4` has 8 changed lines.
- `MethodDeclarations` has 9 changed lines.
- `PropertyDeclarations` has 9 changed lines.
- `WhileStatements` has 9 changed lines.
- `IsPatternExpressions` has 12 changed lines.
- `UsingStatements` has 12 changed lines.
- `SwitchExpressions` has 14 changed lines.
- `SwitchStatements` has 14 changed lines.
- `ForStatements` has 16 changed lines.
- `ForEachStatements` has 18 changed lines.
- `ConstructorDeclarations` has 20 changed lines.
- `VariableDeclarations` has 21 changed lines.

### reference, width 100

11 files differ. Closest first; the diff of each is `diffs/reference-100/`.

- `AttributeListNewLines` has 1 changed lines.
- `Comments_RemoveLinesAfterDocumentation` has 1 changed lines.
- `EmptyLines` has 2 changed lines.
- `FileEncoding_UTF8BOM` has 2 changed lines.
- `UsingDirectives_CSharpierIgnore5` has 2 changed lines.
- `UsingDirectives_CSharpierIgnore7` has 3 changed lines.
- `RawStringLiterals_TrimExtra` has 4 changed lines.
- `UsingDirectives_CSharpierIgnore3` has 4 changed lines.
- `UsingDirectives_CSharpierIgnore6` has 4 changed lines.
- `RawStringLiterals_MovesIndent` has 8 changed lines.
- `UsingDirectives_CSharpierIgnore4` has 8 changed lines.

### edge, width 40

8 files differ. Closest first; the diff of each is `diffs/edge-40/`.

- `long_arguments` has 3 changed lines.
- `long_comment` has 3 changed lines.
- `modifiers_out_of_order` has 3 changed lines.
- `records_patterns` has 3 changed lines.
- `usings_sorted` has 3 changed lines.
- `modifier_order` has 4 changed lines.
- `crlf` has 12 changed lines.
- `deep_indent` has 49 changed lines.

### edge, width 80

3 files differ. Closest first; the diff of each is `diffs/edge-80/`.

- `long_comment` has 3 changed lines.
- `crlf` has 12 changed lines.
- `deep_indent` has 42 changed lines.

### edge, width 100

1 files differ. Closest first; the diff of each is `diffs/edge-100/`.

- `crlf` has 12 changed lines.

### real, width 40

99 files differ. Closest first; the diff of each is `diffs/real-40/`.

- `7d32b70c/src/libraries/Common/src/Polyfills/CharPolyfills.cs` has 5 changed lines.
- `30d28af1/src/coreclr/System.Private.CoreLib/src/System/Threading/ManagedThreadId.CoreCLR.SingleThreading.cs` has 10 changed lines.
- `30d28af1/src/coreclr/nativeaot/System.Private.CoreLib/src/System/Threading/ManagedThreadId.SingleThreading.cs` has 10 changed lines.
- `30d28af1/src/coreclr/nativeaot/System.Private.CoreLib/src/System/Threading/Thread.NativeAot.Unix.SingleThreading.cs` has 18 changed lines.
- `30d28af1/src/coreclr/nativeaot/System.Private.CoreLib/src/System/Threading/Thread.NativeAot.SingleThreading.cs` has 21 changed lines.
- `c0efeca5/src/mono/wasm/Wasm.Build.Tests/IcuShardingTests2.cs` has 22 changed lines.
- `2307f408/src/libraries/System.Security.Cryptography.Pkcs/src/System/Security/Cryptography/Pkcs/EnvelopedCms.Kem.cs` has 31 changed lines.
- `c0efeca5/src/mono/wasm/Wasm.Build.Tests/IcuShardingTests.cs` has 34 changed lines.
- `30d28af1/src/coreclr/System.Private.CoreLib/src/System/Threading/ManagedThreadId.CoreCLR.Multithreading.cs` has 41 changed lines.
- `c26cc057/src/tasks/Common/Builders/AppBuilderTask.cs` has 51 changed lines.
- `2307f408/src/libraries/Common/tests/System/Security/Cryptography/AlgorithmImplementations/CompositeMLKem/CompositeMLKemTestVector.cs` has 103 changed lines.
- `c0efeca5/src/mono/wasm/Wasm.Build.Tests/MemoryTests.cs` has 127 changed lines.
- `c0efeca5/src/mono/wasm/Wasm.Build.Tests/Common/EnvironmentVariables.cs` has 143 changed lines.
- `2307f408/src/libraries/System.Security.Cryptography.Pkcs/tests/Oids.cs` has 170 changed lines.
- `83db2fe0/src/libraries/System.Runtime.InteropServices.JavaScript/tests/JSImportGenerator.UnitTest/UnsafeCodeGeneration.cs` has 185 changed lines.
- `83db2fe0/src/libraries/System.Runtime.InteropServices/gen/Common/MemorySafetyRules.cs` has 194 changed lines.
- `c0efeca5/src/mono/wasm/Wasm.Build.Tests/LibraryInitializerTests.cs` has 241 changed lines.
- `c0efeca5/src/mono/wasm/Wasm.Build.Tests/Templates/NativeBuildTests.cs` has 279 changed lines.
- `c0efeca5/src/mono/wasm/Wasm.Build.Tests/MainWithArgsTests.cs` has 303 changed lines.
- `c0efeca5/src/mono/wasm/Wasm.Build.Tests/NonWasmTemplateBuildTests.cs` has 305 changed lines.
- `c0efeca5/src/mono/wasm/Wasm.Build.Tests/Blazor/SimpleRunTests.cs` has 315 changed lines.
- `950f02ba/src/tools/illink/test/ILLink.RoslynAnalyzer.Tests/TypeClassificationAnalyzerTests.cs` has 326 changed lines.
- `83db2fe0/src/tests/Loader/classloader/MixedMode/MixedMode.cs` has 330 changed lines.
- `c2e4466c/src/libraries/System.Text.Json/tests/System.Text.Json.Tests/Serialization/ConstructorTests.cs` has 341 changed lines.
- `83db2fe0/src/libraries/System.Runtime.InteropServices/tests/ComInterfaceGenerator.Unit.Tests/UnsafeCodeGeneration.cs` has 343 changed lines.
- `c0efeca5/src/mono/wasm/Wasm.Build.Tests/Blazor/AppsettingsTests.cs` has 344 changed lines.
- `c0efeca5/src/mono/wasm/Wasm.Build.Tests/NativeRebuildTests/OptimizationFlagChangeTests.cs` has 349 changed lines.
- `83db2fe0/src/tools/illink/test/ILLink.RoslynAnalyzer.Tests/UnsafeContextCodeFixTests.cs` has 354 changed lines.
- `c0efeca5/src/mono/wasm/Wasm.Build.Tests/NativeRebuildTests/NativeRebuildTestsBase.cs` has 371 changed lines.
- `c0efeca5/src/mono/wasm/Wasm.Build.Tests/Blazor/NoopNativeRebuildTest.cs` has 381 changed lines.
- `c0efeca5/src/mono/wasm/Wasm.Build.Tests/IcuTestsBase.cs` has 398 changed lines.
- `c0efeca5/src/mono/wasm/Wasm.Build.Tests/NativeRebuildTests/FlagsChangeRebuildTest.cs` has 409 changed lines.
- `09687724/src/tools/ilasm/src/ILAssembler/Diagnostic.cs` has 412 changed lines.
- `83db2fe0/src/tools/illink/test/ILLink.RoslynAnalyzer.Tests/UnsafeMigrationTestHelpers.cs` has 419 changed lines.
- `c2e4466c/src/libraries/System.Text.Json/src/System/Text/Json/Serialization/Converters/Object/ObjectConverterFactory.cs` has 421 changed lines.
- `c0efeca5/src/mono/wasm/Wasm.Build.Tests/IcuTests.cs` has 437 changed lines.
- `c0efeca5/src/mono/wasm/Wasm.Build.Tests/NativeBuildTests.cs` has 442 changed lines.
- `4c3c15ce/src/libraries/System.Reflection.Emit/src/System/Reflection/Emit/FieldBuilderImpl.cs` has 457 changed lines.
- `69b973f6/src/tests/async/returns/returns.cs` has 486 changed lines.
- `6b592cdb/src/tools/ilasm/src/ILAssembler/Actions/GrammarActions.Manifest.Typedefs.cs` has 486 changed lines.
- and 59 more

### real, width 80

76 files differ. Closest first; the diff of each is `diffs/real-80/`.

- `30d28af1/src/coreclr/nativeaot/System.Private.CoreLib/src/System/Threading/Thread.NativeAot.SingleThreading.cs` has 2 changed lines.
- `6b592cdb/src/tools/ilasm/src/ILAssembler/Actions/GrammarActions.Instructions.References.cs` has 2 changed lines.
- `83db2fe0/src/libraries/System.Runtime.InteropServices.JavaScript/tests/JSImportGenerator.UnitTest/UnsafeCodeGeneration.cs` has 2 changed lines.
- `83db2fe0/src/tests/Loader/classloader/MixedMode/MixedMode.cs` has 2 changed lines.
- `a0ec7659/src/native/managed/cdac/Microsoft.Diagnostics.DataContractReader.Contracts/Contracts/StackWalk/Context/WasmContext.cs` has 2 changed lines.
- `c0efeca5/src/mono/wasm/Wasm.Build.Tests/Blazor/AssetCachingTests.cs` has 2 changed lines.
- `c0efeca5/src/mono/wasm/Wasm.Build.Tests/Blazor/BuildPublishTests.cs` has 2 changed lines.
- `c0efeca5/src/mono/wasm/Wasm.Build.Tests/NonWasmTemplateBuildTests.cs` has 2 changed lines.
- `c2e4466c/src/libraries/System.Text.Json/tests/System.Text.Json.Tests/Serialization/ConstructorTests.cs` has 2 changed lines.
- `c0efeca5/src/mono/wasm/Wasm.Build.Tests/Blazor/SimpleRunTests.cs` has 3 changed lines.
- `c0efeca5/src/mono/wasm/Wasm.Build.Tests/IcuTests.cs` has 3 changed lines.
- `c0efeca5/src/mono/wasm/Wasm.Build.Tests/MainWithArgsTests.cs` has 3 changed lines.
- `c0efeca5/src/mono/wasm/Wasm.Build.Tests/MemoryTests.cs` has 3 changed lines.
- `c0efeca5/src/mono/wasm/Wasm.Build.Tests/NativeLibraryTests.cs` has 3 changed lines.
- `01308afa/src/tests/async/synchronization-context/synchronization-context.cs` has 4 changed lines.
- `2307f408/src/libraries/System.Security.Cryptography.Pkcs/src/System/Security/Cryptography/Pkcs/EnvelopedCms.Kem.cs` has 4 changed lines.
- `c0efeca5/src/mono/wasm/Wasm.Build.Tests/InvariantGlobalizationTests.cs` has 4 changed lines.
- `57052d55/src/tools/ilasm/tests/ILAssembler.Tests/PreprocessedTokenSourceTests.cs` has 5 changed lines.
- `83db2fe0/src/tools/illink/test/ILLink.RoslynAnalyzer.Tests/UnsafeMigrationTestHelpers.cs` has 5 changed lines.
- `c0efeca5/src/mono/wasm/Wasm.Build.Tests/IcuShardingTests2.cs` has 5 changed lines.
- `6b592cdb/src/tools/ilasm/src/ILAssembler/PseudoCustomAttributes.Identity.cs` has 6 changed lines.
- `a0ec7659/src/coreclr/nativeaot/Runtime.Base/src/System/Runtime/CachedInterfaceDispatch.cs` has 6 changed lines.
- `c0efeca5/src/mono/wasm/Wasm.Build.Tests/IcuTestsBase.cs` has 6 changed lines.
- `c0efeca5/src/mono/wasm/Wasm.Build.Tests/NativeBuildTests.cs` has 6 changed lines.
- `a0ec7659/src/coreclr/nativeaot/System.Private.CoreLib/src/Internal/Runtime/CompilerServices/FunctionPointerOps.cs` has 7 changed lines.
- `09687724/src/tools/ilasm/tests/ILAssembler.Tests/ExportedTypeTests.cs` has 8 changed lines.
- `30d28af1/src/coreclr/nativeaot/System.Private.CoreLib/src/System/Threading/Thread.NativeAot.Multithreading.cs` has 8 changed lines.
- `64088bdd/src/libraries/System.IO.Compression.Brotli/src/System/IO/Compression/dec/BrotliStream.Decompress.cs` has 8 changed lines.
- `2307f408/src/libraries/System.Security.Cryptography.Pkcs/tests/EnvelopedCms/CompositeMLKemEncryptTests.cs` has 9 changed lines.
- `c0efeca5/src/mono/wasm/Wasm.Build.Tests/Blazor/AppsettingsTests.cs` has 10 changed lines.
- `c0efeca5/src/mono/wasm/Wasm.Build.Tests/IcuShardingTests.cs` has 10 changed lines.
- `c0efeca5/src/mono/wasm/Wasm.Build.Tests/NativeRebuildTests/OptimizationFlagChangeTests.cs` has 10 changed lines.
- `c0efeca5/src/mono/wasm/Wasm.Build.Tests/Templates/NativeBuildTests.cs` has 13 changed lines.
- `30d28af1/src/coreclr/nativeaot/System.Private.CoreLib/src/System/Threading/Thread.NativeAot.Windows.cs` has 14 changed lines.
- `83db2fe0/src/libraries/System.Runtime.InteropServices/tests/ComInterfaceGenerator.Unit.Tests/UnsafeCodeGeneration.cs` has 14 changed lines.
- `c0efeca5/src/mono/wasm/Wasm.Build.Tests/BuildTestBase.cs` has 14 changed lines.
- `c0efeca5/src/mono/wasm/Wasm.Build.Tests/WasmSdkBasedProjectProvider.cs` has 14 changed lines.
- `09687724/src/tools/ilasm/src/ILAssembler/Diagnostic.cs` has 15 changed lines.
- `09687724/src/tools/ilasm/tests/ilasm.Tests/CommandLineTests.cs` has 16 changed lines.
- `c0efeca5/src/mono/wasm/Wasm.Build.Tests/SatelliteAssembliesTests.cs` has 18 changed lines.
- and 36 more

### real, width 100

14 files differ. Closest first; the diff of each is `diffs/real-100/`.

- `c0efeca5/src/mono/wasm/Wasm.Build.Tests/Blazor/AppsettingsTests.cs` has 8 changed lines.
- `09687724/src/tools/ilasm/tests/ILAssembler.Tests/NativeExportTests.cs` has 10 changed lines.
- `c0efeca5/src/mono/wasm/Wasm.Build.Tests/Templates/WasmTemplateTests.cs` has 14 changed lines.
- `c0efeca5/src/mono/wasm/Wasm.Build.Tests/GenerateWasmBootJsonTests.cs` has 16 changed lines.
- `c0efeca5/src/mono/wasm/Wasm.Build.Tests/ReadyToRunTests.cs` has 16 changed lines.
- `950f02ba/src/tools/illink/test/ILLink.RoslynAnalyzer.Tests/TypeClassificationAnalyzerTests.cs` has 18 changed lines.
- `c0efeca5/src/mono/wasm/Wasm.Build.Tests/DebugLevelTests.cs` has 26 changed lines.
- `c0efeca5/src/mono/wasm/Wasm.Build.Tests/Blazor/WorkloadRequiredTests.cs` has 32 changed lines.
- `c0efeca5/src/mono/wasm/Wasm.Build.Tests/Templates/WasmTemplateTestsBase.cs` has 46 changed lines.
- `83db2fe0/src/libraries/System.Runtime.InteropServices/tests/LibraryImportGenerator.UnitTests/ConvertToLibraryImportFixerTests.cs` has 64 changed lines.
- `7d32b70c/src/libraries/System.Text.Json/tests/System.Text.Json.Tests/Serialization/EnumConverterTests.cs` has 76 changed lines.
- `c0efeca5/src/mono/wasm/Wasm.Build.Tests/Blazor/EventPipeDiagnosticsTests.cs` has 92 changed lines.
- `c0efeca5/src/mono/wasm/Wasm.Build.Tests/JsonManifestReaderTests.cs` has 112 changed lines.
- `83db2fe0/src/libraries/System.Runtime.InteropServices/tests/ComInterfaceGenerator.Unit.Tests/ComInterfaceGeneratorOutputShape.cs` has 184 changed lines.

## Refusals and regressions

### reference

- `AllowsRefStruct` (40, 80, 100). Šanû refused, line 2: the parser cannot read this
- `BinaryExpressions` (40, 80, 100). Šanû refused, line 50: the parser cannot read this
- `CheckedStatements` (40, 80, 100). Šanû refused, line 7: the parser expected `!` here
- `CompilationUnitIfDirectiveEdgeCase` (40, 80, 100). Šanû refused, line 6: the parser expected `;` here
- `CompilationUnitIfDirectiveEdgeCase2` (40, 80, 100). Šanû refused, line 8: the parser expected `;` here
- `Directives` (40, 80, 100). Šanû refused, line 23: the parser cannot read this
- `Directives_Lists` (40, 80, 100). Šanû refused, line 2: the parser cannot read this
- `Directives_MemberChain` (40, 80, 100). Šanû refused, line 7: the parser cannot read this
- `ExtensionDeclarations` (40, 80, 100). Šanû refused, line 6: the parser cannot read this
- `FileEncoding_USC2LEBOM` (40, 80, 100). Input is not UTF-8
- `IfStatements` (40, 80, 100). Šanû refused, line 19: the parser cannot read this
- `InitializerExpressions` (40, 80, 100). Šanû refused, line 87: the parser cannot read this
- `LabeledBreakContinueStatements` (40, 80, 100). Šanû refused, line 12: the parser cannot read this
- `MemberAccessExpressions` (40, 80, 100). Šanû refused, line 7: the parser expected `!` here
- `MemberLines` (40, 80, 100). Šanû refused, line 26: the parser cannot read this
- `Modifiers_Sort` (40, 80). CSharpier refused,   protected internal delegate void D();
- `Modifiers_Sort_Preprocessors` (40, 80, 100). Šanû refused, line 6: the parser cannot read this
- `ParenthesizedLambdaExpressions` (40, 80, 100). Šanû refused, line 119: the parser cannot read this
- `RecordDeclarations` (40, 80, 100). Šanû refused, line 55: the parser cannot read this
- `TrailingComma` (40, 80, 100). Šanû refused, line 91: the parser cannot read this
- `TrailingComma_Directives` (40, 80, 100). Šanû refused, line 3: the parser cannot read this
- `UncheckedStatements` (40, 80, 100). Šanû refused, line 7: the parser expected `!` here
- `Unions` (40, 80, 100). Šanû refused, line 1: the parser cannot read this
- `UsingDirectives_CSharpierIgnore3` (40, 80). CSharpier refused,   // csharpier-ignore-end
- `UsingDirectives_CSharpierIgnore5` (40, 80). CSharpier refused,   using Microsoft.
- `UsingDirectives_EdgeCase10` (40, 80). CSharpier refused,   public class Foo { }

### edge

- `allows_ref_struct` (40, 80, 100). Šanû refused, line 1: the parser cannot read this
- `if_around_enum_members` (40, 80, 100). Šanû refused, line 5: the parser cannot read this
- `if_around_parameter_list` (40, 80, 100). Šanû refused, line 5: the parser expected `#endif` here
- `syntax_error` (40, 80, 100). CSharpier refused,   (1,22): error CS1513: } expected
- `syntax_error` (40, 80, 100). Šanû refused, line 1: the parser cannot read this

### real

- `01308afa/src/coreclr/System.Private.CoreLib/src/System/Runtime/CompilerServices/AsyncHelpers.CoreCLR.cs` (40, 80, 100). Šanû refused, line 134: the parser cannot read this
- `2307f408/src/libraries/System.Security.Cryptography.Pkcs/src/Internal/Cryptography/Pal/AnyOS/ManagedPal.Kem.cs` (40, 80, 100). Šanû refused, line 413: the parser cannot read this
- `30d28af1/src/coreclr/nativeaot/System.Private.CoreLib/src/System/Runtime/CompilerServices/ClassConstructorRunner.cs` (40, 80, 100). Šanû refused, line 13: the parser cannot read this
- `30d28af1/src/coreclr/nativeaot/System.Private.CoreLib/src/System/Threading/Thread.NativeAot.cs` (40, 80, 100). Šanû refused, line 235: the parser expected `;` here
- `64088bdd/src/libraries/System.IO.Compression.Brotli/tests/CompressionStreamUnitTests.Brotli.cs` (40, 80, 100). Šanû refused, line 55: the parser cannot read this
- `7d32b70c/src/libraries/System.Text.Json/src/System/Text/Json/JsonHelpers.cs` (40, 80, 100). Šanû refused, line 244: the parser cannot read this
- `7d32b70c/src/libraries/System.Text.Json/src/System/Text/Json/Serialization/Converters/Value/EnumConverter.cs` (40, 80, 100). Šanû refused, line 299: the parser expected `#endif` here
- `a0ec7659/src/coreclr/System.Private.CoreLib/src/System/Runtime/ExceptionServices/AsmOffsets.cs` (100). CSharpier refused,   (289,93): error CS1001: Identifier expected
- `a0ec7659/src/coreclr/System.Private.CoreLib/src/System/Runtime/ExceptionServices/AsmOffsets.cs` (80). CSharpier refused,   (295,93): error CS1001: Identifier expected
- `a0ec7659/src/coreclr/System.Private.CoreLib/src/System/Runtime/ExceptionServices/AsmOffsets.cs` (40). CSharpier refused,   (422,93): error CS1001: Identifier expected
- `a0ec7659/src/coreclr/System.Private.CoreLib/src/System/Runtime/ExceptionServices/AsmOffsets.cs` (40, 80, 100). Šanû refused, line 10: the parser cannot read this
- `a0ec7659/src/coreclr/nativeaot/Common/src/Internal/Runtime/CompilerHelpers/StartupCodeHelpers.cs` (40, 80, 100). Šanû refused, line 142: the parser cannot read this
- `a0ec7659/src/coreclr/nativeaot/Runtime.Base/src/System/Runtime/ExceptionHandling.cs` (40, 80, 100). Šanû refused, line 1: the parser cannot read this
- `a0ec7659/src/coreclr/nativeaot/Runtime.Base/src/System/Runtime/ExceptionIDs.cs` (40, 80, 100). Šanû refused, line 16: the parser expected `#endif` here
- `a0ec7659/src/coreclr/nativeaot/System.Private.CoreLib/src/Internal/Runtime/Augments/RuntimeAugments.cs` (40, 80, 100). Šanû refused, line 316: the parser cannot read this
- `a0ec7659/src/coreclr/nativeaot/System.Private.CoreLib/src/System/Runtime/RuntimeImports.cs` (40, 80, 100). Šanû refused, line 15: the parser cannot read this
- `a0ec7659/src/coreclr/nativeaot/System.Private.CoreLib/src/System/RuntimeExceptionHelpers.cs` (40, 80, 100). Šanû refused, line 92: the parser cannot read this
- `a0ec7659/src/coreclr/nativeaot/System.Private.Reflection.Execution/src/Internal/Reflection/Execution/ExecutionEnvironmentImplementation.MappingTables.cs` (40, 80, 100). Šanû refused, line 472: the parser cannot read this
- `a0ec7659/src/coreclr/nativeaot/System.Private.TypeLoader/src/Internal/Runtime/TypeLoader/TypeSystemContextFactory.cs` (40, 80, 100). Šanû refused, line 35: the parser cannot read this
- `a0ec7659/src/coreclr/nativeaot/Test.CoreLib/src/System/RuntimeExceptionHelpers.cs` (40, 80, 100). Šanû refused, line 65: the parser cannot read this
- `a0ec7659/src/libraries/System.Private.CoreLib/src/System/Runtime/InteropServices/RuntimeInformation.cs` (40, 80, 100). CSharpier refused,   (33,19): error CS1525: Invalid expression term ';'
- `a0ec7659/src/libraries/System.Private.CoreLib/src/System/SpanHelpers.ByteMemOps.cs` (40, 80, 100). Šanû refused, line 555: the parser cannot read this
- `c0efeca5/src/mono/wasm/Wasm.Build.Tests/Common/BuildEnvironment.cs` (40, 80, 100). Šanû refused, line 39: the parser cannot read this
- `c0efeca5/src/tasks/Microsoft.NET.Sdk.WebAssembly.Pack.Tasks/GenerateWasmBootJson.cs` (40, 80, 100). Šanû refused, line 622: the parser cannot read this
- `c3c29959/src/libraries/System.IO.Compression/src/System/IO/Compression/ZipArchiveEntry.cs` (40, 80, 100). Šanû refused, line 766: the parser cannot read this
- `c3c29959/src/libraries/System.IO.Compression/tests/ZipArchive/zip_LargeFiles.cs` (40, 80, 100). Šanû refused, line 28: the parser cannot read this
- `c3c29959/src/libraries/System.IO.Compression/tests/ZipArchive/zip_UpdateTests.cs` (40, 80, 100). Šanû refused, line 19: the parser cannot read this
- `e2d6603f/src/libraries/System.Private.CoreLib/src/System/MemoryExtensions.cs` (40, 80, 100). Šanû refused, line 4198: the parser cannot read this
- `e2d6603f/src/libraries/System.Private.CoreLib/src/System/String.cs` (40, 80, 100). Šanû refused, line 326: the parser cannot read this
- `e2d6603f/src/libraries/System.Private.CoreLib/src/System/Text/StringBuilder.cs` (40, 80, 100). Šanû refused, line 2366: the parser cannot read this
