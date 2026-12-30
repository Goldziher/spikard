// Loads the native library through the C# binding and does nothing else.
//
// `python3 scripts/check_ffi.py abi -- dotnet run crates/spikard-ffi/tests/abi/LoadNative.cs` runs it
// against a library with another ABI version.
#:project ../../../../packages/csharp/Spikard/Spikard.csproj

using System.Runtime.CompilerServices;

var native = typeof(Spikard.ServerConfig).Assembly.GetType("Spikard.NativeMethods", throwOnError: true)!;
RuntimeHelpers.RunClassConstructor(native.TypeHandle);
