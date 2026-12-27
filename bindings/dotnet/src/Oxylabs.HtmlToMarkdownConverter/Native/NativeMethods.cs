using System.Diagnostics.CodeAnalysis;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Runtime.Loader;

[assembly: DefaultDllImportSearchPaths(DllImportSearchPath.AssemblyDirectory | DllImportSearchPath.SafeDirectories)]

namespace Oxylabs.HtmlToMarkdownConverter.Native;

internal static partial class NativeMethods
{
    internal const string LibraryName = "htm";
    internal const string LibraryPathEnvVar = "HTM_LIBRARY_PATH";
    internal const uint ExpectedAbiVersion = 2;
    internal const int StatusOk = 0;

    private static readonly Lock InitLock = new();
    private static volatile bool s_abiVerified;

    // The library the first import bound: every later import uses it too, so a result is always
    // freed by the library that made it, whatever HTM_LIBRARY_PATH says by then.
    private static nint s_library;

    static NativeMethods()
    {
        NativeLibrary.SetDllImportResolver(typeof(NativeMethods).Assembly, ResolveLibrary);
    }

    internal static void EnsureInitialized()
    {
        if (s_abiVerified)
        {
            return;
        }

        lock (InitLock)
        {
            if (s_abiVerified)
            {
                return;
            }

            uint version;
            try
            {
                version = AbiVersion();
            }
            catch (DllNotFoundException e) when (string.IsNullOrEmpty(Environment.GetEnvironmentVariable(LibraryPathEnvVar)))
            {
                // Its message says where the library was looked for, or why it did not load (such as
                // a missing dependency); a plugin's load context may have searched as well.
                throw new DllNotFoundException(
                    $"Unable to load the native library '{LibraryName}' for runtime '{RuntimeInformation.RuntimeIdentifier}': {e.Message} " +
                    $"Ensure the platform native binary is available under runtimes/<rid>/native/, or set {LibraryPathEnvVar} to the absolute path of the library.",
                    e);
            }

            ValidateAbiVersion(version);
            s_abiVerified = true;
        }
    }

    internal static void ValidateAbiVersion(uint actualVersion)
    {
        if (actualVersion != ExpectedAbiVersion)
        {
            throw new InvalidOperationException(
                $"Incompatible native library '{LibraryName}' ABI version: expected {ExpectedAbiVersion}, got {actualVersion}. " +
                $"Ensure the native binary matches this package version or check {LibraryPathEnvVar}.");
        }
    }

    internal static nint ResolveLibrary(
        string libraryName,
        Assembly assembly,
        DllImportSearchPath? _)
    {
        if (!string.Equals(libraryName, LibraryName, StringComparison.Ordinal))
        {
            return IntPtr.Zero;
        }

        nint library = Volatile.Read(ref s_library);
        return library != IntPtr.Zero ? library : Remember(Find(assembly));
    }

    private static nint Remember(nint handle)
    {
        if (handle == IntPtr.Zero)
        {
            return IntPtr.Zero;
        }

        nint first = Interlocked.CompareExchange(ref s_library, handle, IntPtr.Zero);
        return first == IntPtr.Zero ? handle : first;
    }

    private static nint Find(Assembly assembly)
    {
        string? overridePath = Environment.GetEnvironmentVariable(LibraryPathEnvVar);
        if (!string.IsNullOrEmpty(overridePath))
        {
            return LoadFromOverridePath(overridePath);
        }

        // Only by its full path, in the folders the runtime would search for it (the
        // package's runtimes/<rid>/native folder among them), the assembly's folder, and the
        // app's folder (single-file and Native AOT apps). A bare name would let the system
        // search too, and on macOS and Linux that may be the current folder.
        string fileName = GetPlatformLibraryFileName();
        foreach (string folder in SearchFolders(assembly))
        {
            string candidate = Path.Combine(folder, fileName);
            if (Path.IsPathFullyQualified(candidate) && File.Exists(candidate))
            {
                try
                {
                    return NativeLibrary.Load(candidate); // Throws with the system's reason.
                }
                catch (BadImageFormatException ex)
                {
                    throw new DllNotFoundException($"Cannot load '{candidate}': {ex.Message}", ex);
                }
            }
        }

        // Not found: the runtime goes on (a plugin's load context, a host's ResolvingUnmanagedDll
        // handler), except in the default load context on macOS and Linux, where the runtime's
        // own search would ask the system for the bare name.
        if (OperatingSystem.IsWindows() || AssemblyLoadContext.GetLoadContext(assembly) != AssemblyLoadContext.Default)
        {
            return IntPtr.Zero;
        }

        throw new DllNotFoundException(
            $"'{fileName}' is not in any of these folders: {string.Join(", ", SearchFolders(assembly))}.");
    }

    [UnconditionalSuppressMessage(
        "SingleFile",
        "IL3000:Avoid accessing Assembly file path when publishing as a single file",
        Justification = "An empty Location (single-file apps) is skipped; AppContext.BaseDirectory is searched for those apps.")]
    private static IEnumerable<string> SearchFolders(Assembly assembly)
    {
        if (AppContext.GetData("NATIVE_DLL_SEARCH_DIRECTORIES") is string folders)
        {
            foreach (string folder in folders.Split(Path.PathSeparator, StringSplitOptions.RemoveEmptyEntries))
            {
                yield return folder;
            }
        }

        if (Path.GetDirectoryName(assembly.Location) is { Length: > 0 } assemblyFolder)
        {
            yield return assemblyFolder;
        }

        yield return AppContext.BaseDirectory;
    }

    private static string GetPlatformLibraryFileName()
    {
        if (OperatingSystem.IsWindows())
        {
            return "htm.dll";
        }

        if (OperatingSystem.IsMacOS())
        {
            return "libhtm.dylib";
        }

        return "libhtm.so";
    }

    internal static nint LoadFromOverridePath(string overridePath)
    {
        // Not IsPathRooted: on Windows it also accepts \dir\htm.dll and C:dir\htm.dll, which
        // depend on the current drive or folder.
        if (!Path.IsPathFullyQualified(overridePath))
        {
            throw new DllNotFoundException(
                $"Cannot load native library from {LibraryPathEnvVar}='{overridePath}': the path must be an absolute path.");
        }

        if (!File.Exists(overridePath))
        {
            throw new DllNotFoundException(
                $"Cannot load native library from {LibraryPathEnvVar}='{overridePath}': file does not exist.");
        }

        try
        {
            return NativeLibrary.Load(overridePath);
        }
        catch (Exception ex) when (ex is DllNotFoundException or BadImageFormatException)
        {
            throw new DllNotFoundException(
                $"Cannot load native library from {LibraryPathEnvVar}='{overridePath}': {ex.Message}",
                ex);
        }
    }

    [LibraryImport(LibraryName, EntryPoint = "htm_abi_version")]
    internal static partial uint AbiVersion();

    [LibraryImport(LibraryName, EntryPoint = "htm_convert")]
    internal static unsafe partial SafeHtmResultHandle Convert(
        byte* html,
        nuint htmlLen,
        byte* optionsJson,
        nuint optionsLen,
        byte* fallbackJson,
        nuint fallbackLen,
        byte* apiKey,
        nuint apiKeyLen);

    [LibraryImport(LibraryName, EntryPoint = "htm_convert_bytes")]
    internal static unsafe partial SafeHtmResultHandle ConvertBytes(
        byte* html,
        nuint htmlLen,
        byte* optionsJson,
        nuint optionsLen,
        byte* fallbackJson,
        nuint fallbackLen,
        byte* apiKey,
        nuint apiKeyLen);

    [LibraryImport(LibraryName, EntryPoint = "htm_convert_url")]
    internal static unsafe partial SafeHtmResultHandle ConvertUrl(
        byte* url,
        nuint urlLen,
        byte* optionsJson,
        nuint optionsLen,
        byte* fallbackJson,
        nuint fallbackLen,
        byte* apiKey,
        nuint apiKeyLen);

    [LibraryImport(LibraryName, EntryPoint = "htm_result_status")]
    internal static partial int ResultStatus(SafeHtmResultHandle result);

    [LibraryImport(LibraryName, EntryPoint = "htm_result_view")]
    internal static unsafe partial HtmView* ResultView(SafeHtmResultHandle result);

    [LibraryImport(LibraryName, EntryPoint = "htm_result_json")]
    internal static unsafe partial byte* ResultJson(SafeHtmResultHandle result, out nuint outLen);

    [LibraryImport(LibraryName, EntryPoint = "htm_result_error_code")]
    internal static unsafe partial byte* ResultErrorCode(SafeHtmResultHandle result, out nuint outLen);

    [LibraryImport(LibraryName, EntryPoint = "htm_result_error_message")]
    internal static unsafe partial byte* ResultErrorMessage(SafeHtmResultHandle result, out nuint outLen);

    [LibraryImport(LibraryName, EntryPoint = "htm_result_http_status")]
    internal static partial int ResultHttpStatus(SafeHtmResultHandle result);

    [LibraryImport(LibraryName, EntryPoint = "htm_result_free")]
    internal static partial void ResultFree(nint result);
}
