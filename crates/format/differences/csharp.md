# C# differences at width 100

CSharpier 1.4.2 is the reference. At width 100, the reference set uses its checked-in expected output. The edge and real sets use live CSharpier output. Run `bin/format-compare csharp` to regenerate the report and full diffs.

| Set | Byte matches across all inputs | Byte matches where both outputs exist |
| --- | ---: | ---: |
| Reference | 177/210 (84.3%) | 177/188 (94.1%) |
| Edge | 31/36 (86.1%) | 31/32 (96.9%) |
| Real | 85/126 (67.5%) | 85/99 (85.9%) |

Tree-sitter refused 21 UTF-8 reference inputs, four edge inputs and 26 real inputs. One edge and one real refusal also failed in CSharpier. One reference input uses UCS-2. Every formatted output passed the meaning check and was identical on the second pass at all three widths.

## Reference differences

The excerpts below are short slices of the actual diffs. `[N spaces]` records leading spaces and `BOM` the leading UTF-8 byte order mark; other text is literal. Preserving raw literal bytes is intentional: changing both the content and delimiter margin may retain the runtime value for a particular valid literal, but does not preserve its source bytes. We do not claim every indentation change is semantically safe.

### `AttributeListNewLines`

- CSharpier emits `(no line)`.
- Šanû emits `(blank line)`.

Šanû retains an authored blank line before the comment.

### `Comments_RemoveLinesAfterDocumentation`

- CSharpier emits `(no line)`.
- Šanû emits `(blank line)`.

Šanû retains an authored blank line before the member.

### `EmptyLines`

- CSharpier emits `BOMnamespace Namespace`.
- Šanû emits `namespace Namespace`.

The stored fixture has a byte order mark. Šanû strips it before parsing, matching the pinned reference tool's UTF-8 output on standard output.

### `FileEncoding_UTF8BOM`

- CSharpier emits `BOMpublic class ClassName`.
- Šanû emits `public class ClassName`.

The stored fixture has a byte order mark. Šanû strips it before parsing, matching the pinned reference tool's UTF-8 output on standard output.

### `RawStringLiterals_MovesIndent`

- CSharpier emits `[4 spaces] Indent based on previous line`.
- Šanû emits `[12 spaces] Indent based on previous line`.

Šanû preserves the source raw-string text and delimiter margin.

### `RawStringLiterals_TrimExtra`

- CSharpier emits `(blank line)`.
- Šanû emits `[2 spaces] (blank line)`.

Šanû preserves the two spaces on the blank line inside the raw literal.

### `UsingDirectives_CSharpierIgnore3`

- CSharpier emits `using C; and using D;` before `// csharpier-ignore-start`.
- Šanû emits `using C; and using D;` after `// csharpier-ignore-end`.

Šanû leaves the using directives on their original side of the ignore range.

### `UsingDirectives_CSharpierIgnore4`

- CSharpier emits `using C; and using D;` before `// csharpier-ignore-start`.
- Šanû emits `using C; and using D;` after `// csharpier-ignore-end`.

Šanû leaves the using directives on their original side of the ignore range. It keeps one of the four blank lines before the next range so that the two ranges remain distinct in a diff.

### `UsingDirectives_CSharpierIgnore5`

- CSharpier emits `using D;` before `// csharpier-ignore-start`.
- Šanû emits `using D;` after `// csharpier-ignore-end`.

Šanû leaves the using directive on its original side of the ignore and conditional range.

### `UsingDirectives_CSharpierIgnore6`

- CSharpier emits `using D;` before `// csharpier-ignore-start`.
- Šanû emits `using D;` after `// csharpier-ignore-end`.

Šanû leaves the using directive on its original side of the ignore and conditional range. It retains one authored blank line after the ignore marker and one before the using directive after `#endif`.

### `UsingDirectives_CSharpierIgnore7`

CSharpier adds one blank line before `// csharpier-ignore-end` and emits three after `#endif`. Šanû emits none before the ignore end and one after `#endif`.

The source has no blank line before the ignore end. Keeping that boundary as written and carrying forward the one authored blank line after `#endif` keeps the two blocks distinct without extra space in a diff.

## Edge difference

For `crlf`, CSharpier emits CRLF (`0D 0A`) and Šanû emits LF (`0A`). The formatter contract normalizes output line endings to LF.

## Real differences

The following files contain raw literal text whose source bytes Šanû preserves. Each excerpt is a short changed line from the width-100 diff, with leading spaces counted. CSharpier can shift both body and delimiter margins. These records do not assert that every literal margin change changes the runtime value. Interpolation expressions remain syntax and are not covered by this rationale.

### `09687724/src/tools/ilasm/tests/ILAssembler.Tests/NativeExportTests.cs`

- CSharpier emits `[20 spaces] .data tls TlsValue = int32(0x11223344)`.
- Šanû emits `[18 spaces] .data tls TlsValue = int32(0x11223344)`.

Šanû preserves the source bytes inside the literal.

### `7d32b70c/src/libraries/System.Text.Json/tests/System.Text.Json.Tests/Serialization/EnumConverterTests.cs`

- CSharpier emits `[20 spaces] "1"`.
- Šanû emits `[16 spaces] "1"`.

Šanû keeps the literal text and the closing delimiter at their source margins.

### `83db2fe0/src/libraries/System.Runtime.InteropServices/tests/ComInterfaceGenerator.Unit.Tests/ComInterfaceGeneratorOutputShape.cs`

- CSharpier emits `(blank line)`.
- Šanû emits `[16 spaces] (blank line)`.

Šanû preserves the source bytes inside the literal.

### `83db2fe0/src/libraries/System.Runtime.InteropServices/tests/LibraryImportGenerator.UnitTests/ConvertToLibraryImportFixerTests.cs`

- CSharpier emits `[17 spaces] using System.Runtime.InteropServices;`.
- Šanû emits `[16 spaces] using System.Runtime.InteropServices;`.

Šanû preserves the source bytes inside the literal.

### `950f02ba/src/tools/illink/test/ILLink.RoslynAnalyzer.Tests/TypeClassificationAnalyzerTests.cs`

- CSharpier emits `[24 spaces] using System.Diagnostics.CodeAnalysis;`.
- Šanû emits `[20 spaces] using System.Diagnostics.CodeAnalysis;`.

Šanû preserves the source bytes inside the literal.

### `c0efeca5/src/mono/wasm/Wasm.Build.Tests/Blazor/AppsettingsTests.cs`

- CSharpier emits `[24 spaces] System.Console.WriteLine($"appSettings Exists '{File.Exists("/appsettings.json")}'");`.
- Šanû emits `[20 spaces] System.Console.WriteLine($"appSettings Exists '{File.Exists("/appsettings.json")}'");`.

Šanû preserves the source bytes inside the literal.

### `c0efeca5/src/mono/wasm/Wasm.Build.Tests/Blazor/EventPipeDiagnosticsTests.cs`

- CSharpier emits `[16 spaces] for(int i = 0; i < 100; i++)`.
- Šanû emits `[20 spaces] for(int i = 0; i < 100; i++)`.

Šanû preserves the source bytes inside the literal.

### `c0efeca5/src/mono/wasm/Wasm.Build.Tests/Blazor/WorkloadRequiredTests.cs`

- CSharpier emits `[12 spaces] private int currentCount = 0;`.
- Šanû emits `[8 spaces] private int currentCount = 0;`.

Šanû preserves the source bytes inside the literal.

### `c0efeca5/src/mono/wasm/Wasm.Build.Tests/DebugLevelTests.cs`

- CSharpier emits `[12 spaces] <PublishTrimmed>true</PublishTrimmed>`.
- Šanû emits `[16 spaces] <PublishTrimmed>true</PublishTrimmed>`.

Šanû preserves the source bytes inside the literal.

### `c0efeca5/src/mono/wasm/Wasm.Build.Tests/GenerateWasmBootJsonTests.cs`

- CSharpier emits `[12 spaces] {`.
- Šanû emits `[16 spaces] {`.

Šanû preserves the source bytes inside the literal.

### `c0efeca5/src/mono/wasm/Wasm.Build.Tests/JsonManifestReaderTests.cs`

- CSharpier emits `[8 spaces] {`.
- Šanû emits `⇥⇥{`.

Šanû preserves the source bytes inside the literal.

### `c0efeca5/src/mono/wasm/Wasm.Build.Tests/ReadyToRunTests.cs`

- CSharpier emits `[16 spaces] <EnableDiagnostics>true</EnableDiagnostics>`.
- Šanû emits `[20 spaces] <EnableDiagnostics>true</EnableDiagnostics>`.

Šanû preserves the source bytes inside the literal.

### `c0efeca5/src/mono/wasm/Wasm.Build.Tests/Templates/WasmTemplateTests.cs`

- CSharpier emits `[16 spaces] <Target Name="CheckLinkedFiles" AfterTargets="ILLink">`.
- Šanû emits `[20 spaces] <Target Name="CheckLinkedFiles" AfterTargets="ILLink">`.

Šanû preserves the source bytes inside the literal.

### `c0efeca5/src/mono/wasm/Wasm.Build.Tests/Templates/WasmTemplateTestsBase.cs`

- CSharpier emits `[20 spaces] <WasmBundlerFriendlyBootConfig>true</WasmBundlerFriendlyBootConfig>`.
- Šanû emits `[16 spaces] <WasmBundlerFriendlyBootConfig>true</WasmBundlerFriendlyBootConfig>`.

Šanû preserves the XML literal text and its source margin. Inside the raw interpolation hole it breaks the `Replace` call in the same places as CSharpier.

## Refusals

These are first parser diagnostics, not necessarily a complete account of each file. A refusal does not establish that the source is invalid C#.

### Reference syntax, 21 UTF-8 files

- `AllowsRefStruct` (allows-ref-struct constraint).
- `BinaryExpressions` (#pragma).
- `CheckedStatements` (expected `!` at `checked(++i);`).
- `CompilationUnitIfDirectiveEdgeCase` (expected `;` at namespace).
- `CompilationUnitIfDirectiveEdgeCase2` (same).
- `Directives` (#endif).
- `Directives_Lists` (#if in base list).
- `Directives_MemberChain` (#if).
- `ExtensionDeclarations` (extension declaration).
- `IfStatements` (statement token).
- `InitializerExpressions` (# pragma).
- `LabeledBreakContinueStatements` (`continue outer;`).
- `MemberAccessExpressions` (expected `!` before member).
- `MemberLines` (destructor).
- `Modifiers_Sort_Preprocessors` (directive around modifier).
- `ParenthesizedLambdaExpressions` (call in parameter list).
- `RecordDeclarations` (`closed record`).
- `TrailingComma` (#if).
- `TrailingComma_Directives` (directive in expression).
- `UncheckedStatements` (expected `!`).
- `Unions` (union declaration).

### Encoding and reference-tool failures

`FileEncoding_USC2LEBOM` uses UCS-2. Šanû's input requires UTF-8. The comparison keeps the original bytes and skips the reference run for this fixture at all widths.

At widths 40 and 80 CSharpier also refuses `Modifiers_Sort` (protected/internal delegate), `UsingDirectives_CSharpierIgnore3` (end marker), `UsingDirectives_CSharpierIgnore5` (`using Microsoft.`), and `UsingDirectives_EdgeCase10` (`public class Foo { }`). These are separate from the 21 parser syntax refusals.

At width 100 CSharpier refuses edge `syntax_error` (CS1513, expected `}`), real `a0ec7659/src/coreclr/System.Private.CoreLib/src/System/Runtime/ExceptionServices/AsmOffsets.cs` (CS1001, identifier expected), and real `a0ec7659/src/libraries/System.Private.CoreLib/src/System/Runtime/InteropServices/RuntimeInformation.cs` (CS1525, invalid expression term `;`). The first two also fail Šanû's parser; the last parses in Šanû.

### Edge syntax, 4 files

- `allows_ref_struct` (unsupported constraint).
- `if_around_enum_members` (conditional branch item).
- `if_around_parameter_list` (expected `#endif`).
- `syntax_error` (intentionally malformed input).

### Real syntax, 26 files

- `c0efeca5/src/mono/wasm/Wasm.Build.Tests/Common/BuildEnvironment.cs` (line 39: cannot read; `"wasi-wasm"`).
- `c0efeca5/src/tasks/Microsoft.NET.Sdk.WebAssembly.Pack.Tasks/GenerateWasmBootJson.cs` (line 622: cannot read; `#else`).
- `2307f408/src/libraries/System.Security.Cryptography.Pkcs/src/Internal/Cryptography/Pal/AnyOS/ManagedPal.Kem.cs` (line 413: cannot read; allows-ref-struct constraint).
- `a0ec7659/src/coreclr/System.Private.CoreLib/src/System/Runtime/ExceptionServices/AsmOffsets.cs` (line 10: cannot read; `#endif`).
- `a0ec7659/src/coreclr/nativeaot/Common/src/Internal/Runtime/CompilerHelpers/StartupCodeHelpers.cs` (line 142: cannot read; assignment to `Unsafe.Add` ref return).
- `a0ec7659/src/coreclr/nativeaot/Runtime.Base/src/System/Runtime/ExceptionHandling.cs` (line 1: cannot read).
- `a0ec7659/src/coreclr/nativeaot/Runtime.Base/src/System/Runtime/ExceptionIDs.cs` (line 16: expected `#endif`; `AccessViolation = 9`).
- `a0ec7659/src/coreclr/nativeaot/System.Private.CoreLib/src/Internal/Runtime/Augments/RuntimeAugments.cs` (line 316: cannot read; assignment to `Unsafe.Add` ref return).
- `a0ec7659/src/coreclr/nativeaot/System.Private.CoreLib/src/System/Runtime/RuntimeImports.cs` (line 15: cannot read; namespace).
- `a0ec7659/src/coreclr/nativeaot/System.Private.CoreLib/src/System/RuntimeExceptionHelpers.cs` (line 92: cannot read; case label).
- `a0ec7659/src/coreclr/nativeaot/System.Private.Reflection.Execution/src/Internal/Reflection/Execution/ExecutionEnvironmentImplementation.MappingTables.cs` (line 472: cannot read; `else`).
- `a0ec7659/src/coreclr/nativeaot/System.Private.TypeLoader/src/Internal/Runtime/TypeLoader/TypeSystemContextFactory.cs` (line 35: cannot read; architecture member).
- `a0ec7659/src/coreclr/nativeaot/Test.CoreLib/src/System/RuntimeExceptionHelpers.cs` (line 65: cannot read; case label).
- `a0ec7659/src/libraries/System.Private.CoreLib/src/System/SpanHelpers.ByteMemOps.cs` (line 555: cannot read; assignment to `Unsafe.Add` ref return).
- `e2d6603f/src/libraries/System.Private.CoreLib/src/System/MemoryExtensions.cs` (line 4198: cannot read; allows-ref-struct constraint).
- `e2d6603f/src/libraries/System.Private.CoreLib/src/System/String.cs` (line 326: cannot read; allows-ref-struct constraint).
- `e2d6603f/src/libraries/System.Private.CoreLib/src/System/Text/StringBuilder.cs` (line 2366: cannot read; assignment to `Unsafe.Add` ref return).
- `30d28af1/src/coreclr/nativeaot/System.Private.CoreLib/src/System/Runtime/CompilerServices/ClassConstructorRunner.cs` (line 13: cannot read; namespace).
- `30d28af1/src/coreclr/nativeaot/System.Private.CoreLib/src/System/Threading/Thread.NativeAot.cs` (line 235: expected `;`; using statement).
- `01308afa/src/coreclr/System.Private.CoreLib/src/System/Runtime/CompilerServices/AsyncHelpers.CoreCLR.cs` (line 134: cannot read; assignment to `Unsafe.Add` ref return).
- `64088bdd/src/libraries/System.IO.Compression.Brotli/tests/CompressionStreamUnitTests.Brotli.cs` (line 55: cannot read; `async` identifier).
- `c3c29959/src/libraries/System.IO.Compression/src/System/IO/Compression/ZipArchiveEntry.cs` (line 766: cannot read; `if`).
- `c3c29959/src/libraries/System.IO.Compression/tests/ZipArchive/zip_LargeFiles.cs` (line 28: cannot read; `async` argument).
- `c3c29959/src/libraries/System.IO.Compression/tests/ZipArchive/zip_UpdateTests.cs` (line 19: cannot read; `async` value).
- `7d32b70c/src/libraries/System.Text.Json/src/System/Text/Json/JsonHelpers.cs` (line 244: cannot read; class declaration).
- `7d32b70c/src/libraries/System.Text.Json/src/System/Text/Json/Serialization/Converters/Value/EnumConverter.cs` (line 299: expected `#endif`; parameter list).

The reference and edge regression inventory is in `crates/format/tests/reference.rs`.

## Narrow widths

The real corpus passes the 40- and 80-column check. Šanû tries the four-space layout first and tests a two-space layout when deep indentation leaves too little room. It then looks for safe breaks between syntax tokens on any code lines still over the width. The narrow layout must pass the meaning check and settle on the same output on a repeat pass.

- `MethodBodyWriter.cs` and `EntityRegistry.cs` fit their field declarations by moving `= new();` to the continuation line. CSharpier breaks after `=` and runs one column over the width.
- `ProjectProviderBase.cs` fits a named argument by breaking after the colon. CSharpier keeps both identifiers on one line, which runs over 80 columns.
- `NativeExportTests.cs` fits a long method declaration by breaking before the method name. CSharpier keeps the name beside the return type on an 84-column line.

The audit reports exact byte spans for lines containing an indivisible token or protected text. Literal content, multiline block comments, directive headers, ignored regions and generated text keep their required structure. The report leaves any unexplained overlong line open. See `reports/csharp.md` for the counts and run the comparison for `reports/diffs/width.tsv`.
