using System.Diagnostics;
using Oxylabs.HtmlToMarkdownConverter.Native;
using Xunit;

namespace Oxylabs.HtmlToMarkdownConverter.Tests;

public sealed class LibraryLoadTests
{
    [Fact]
    public void NativeAbiVersionIsTwo()
    {
        Assert.Equal(2u, NativeMethods.ExpectedAbiVersion);
        Assert.Equal(NativeMethods.ExpectedAbiVersion, NativeMethods.AbiVersion());
        NativeMethods.ValidateAbiVersion(2);
    }

    [Theory]
    [InlineData(0u)]
    [InlineData(1u)]
    [InlineData(3u)]
    [InlineData(99u)]
    public void AbiVersionMismatchThrowsClearException(uint badVersion)
    {
        InvalidOperationException ex = Assert.Throws<InvalidOperationException>(
            () => NativeMethods.ValidateAbiVersion(badVersion));

        Assert.Contains("ABI version", ex.Message, StringComparison.Ordinal);
        Assert.Contains(badVersion.ToString(System.Globalization.CultureInfo.InvariantCulture), ex.Message, StringComparison.Ordinal);
        Assert.Contains(NativeMethods.LibraryPathEnvVar, ex.Message, StringComparison.Ordinal);
    }

    [Fact]
    public void RelativeLibraryPathOverrideThrowsClearErrorNamingVariable()
    {
        DllNotFoundException ex = Assert.Throws<DllNotFoundException>(
            () => NativeMethods.LoadFromOverridePath("relative/libhtm.dylib"));

        Assert.Contains(NativeMethods.LibraryPathEnvVar, ex.Message, StringComparison.Ordinal);
        Assert.Contains("absolute", ex.Message, StringComparison.OrdinalIgnoreCase);
    }

    [Fact]
    public void MissingLibraryPathOverrideThrowsClearErrorNamingVariable()
    {
        string missing = Path.Combine(Path.GetTempPath(), $"missing-htm-{Guid.NewGuid():N}.dylib");
        DllNotFoundException ex = Assert.Throws<DllNotFoundException>(
            () => NativeMethods.LoadFromOverridePath(missing));

        Assert.Contains(NativeMethods.LibraryPathEnvVar, ex.Message, StringComparison.Ordinal);
        Assert.Contains(missing, ex.Message, StringComparison.Ordinal);
    }

    [Fact]
    public void InvalidBinaryAtLibraryPathOverrideThrowsClearErrorNamingVariable()
    {
        string tempFile = Path.Combine(Path.GetTempPath(), $"not-a-dylib-{Guid.NewGuid():N}.dylib");
        File.WriteAllText(tempFile, "not a native shared library");
        try
        {
            DllNotFoundException ex = Assert.Throws<DllNotFoundException>(
                () => NativeMethods.LoadFromOverridePath(tempFile));

            Assert.Contains(NativeMethods.LibraryPathEnvVar, ex.Message, StringComparison.Ordinal);
            Assert.Contains(tempFile, ex.Message, StringComparison.Ordinal);
        }
        finally
        {
            File.Delete(tempFile);
        }
    }

    [Fact]
    public void FreshProcessWithMissingLibraryPathOverrideReportsVariableInException()
    {
        string badPath = Path.Combine(Path.GetTempPath(), $"nonexistent-{Guid.NewGuid():N}.dylib");
        (int exitCode, string output) = RunLoadProbe("load-bad-path", badPath);

        Assert.True(exitCode == 0, output);
    }

    [Fact]
    public void FreshProcessWithRelativeLibraryPathOverrideReportsVariableInException()
    {
        (int exitCode, string output) = RunLoadProbe("load-bad-path", "relative/libhtm.dylib");

        Assert.True(exitCode == 0, output);
    }

    [Fact]
    public void FreshProcessWithInvalidBinaryAtLibraryPathReportsVariableInException()
    {
        string tempFile = Path.Combine(Path.GetTempPath(), $"corrupt-{Guid.NewGuid():N}.dylib");
        File.WriteAllText(tempFile, "not a shared library");
        try
        {
            (int exitCode, string output) = RunLoadProbe("load-bad-path", tempFile);
            Assert.True(exitCode == 0, output);
        }
        finally
        {
            File.Delete(tempFile);
        }
    }

    [Fact]
    public void FreshProcessWithoutBundledOrOverrideLibraryReportsVariableInException()
    {
        // Only assert missing default library when no bundled native binary exists next to the test output.
        string runtimesDir = Path.Combine(AppContext.BaseDirectory, "runtimes");
        Assert.SkipWhen(Directory.Exists(runtimesDir), "a bundled library is next to the test output");

        (int exitCode, string output) = RunLoadProbe("load-unset-path", null);
        Assert.True(exitCode == 0, output);
    }

    /// <summary>
    /// A library in the current folder is never loaded: a folder the user runs a program from
    /// (a download, a shared folder) may hold one that someone else put there. On Linux, an empty
    /// entry in LD_LIBRARY_PATH names the current folder too.
    /// </summary>
    [Fact]
    public void FreshProcessNeverLoadsALibraryFromTheCurrentFolder()
    {
        string runtimesDir = Path.Combine(AppContext.BaseDirectory, "runtimes");
        Assert.SkipWhen(Directory.Exists(runtimesDir), "a bundled library is next to the test output");
        string? library = Environment.GetEnvironmentVariable(NativeMethods.LibraryPathEnvVar);
        Assert.SkipWhen(string.IsNullOrEmpty(library), "needs HTM_LIBRARY_PATH");

        string folder = Directory.CreateTempSubdirectory("htm-cwd-").FullName;
        try
        {
            File.Copy(library, Path.Combine(folder, Path.GetFileName(library)));
            ProcessStartInfo psi = CreateChildProbeProcess("load-unset-path");
            psi.Environment.Remove(NativeMethods.LibraryPathEnvVar);
            psi.WorkingDirectory = folder;
            if (OperatingSystem.IsLinux())
            {
                psi.Environment["LD_LIBRARY_PATH"] = ":";
            }

            (int exitCode, string output) = RunChild(psi);
            Assert.True(exitCode == 0, output);
        }
        finally
        {
            Directory.Delete(folder, recursive: true);
        }
    }

    /// <summary>
    /// Every function comes from the library loaded first, though HTM_LIBRARY_PATH changes later:
    /// results must be freed by the library that made them.
    /// </summary>
    [Fact]
    public void FreshProcessKeepsTheFirstLibraryWhenLibraryPathChanges()
    {
        string? library = Environment.GetEnvironmentVariable(NativeMethods.LibraryPathEnvVar);
        Assert.SkipWhen(string.IsNullOrEmpty(library), "needs HTM_LIBRARY_PATH");

        (int exitCode, string output) = RunLoadProbe("load-path-changed", library);
        Assert.True(exitCode == 0, output);
    }

    internal static void ProbeLibraryPathChangedAfterLoading()
    {
        NativeMethods.EnsureInitialized(); // Binds htm_abi_version only.
        Environment.SetEnvironmentVariable(NativeMethods.LibraryPathEnvVar, "relative/libhtm.dylib");
        Assert.Contains("hi", HtmlConverter.Convert("<p>hi</p>").Markdown, StringComparison.Ordinal);
    }

    internal static void ProbeBadLibraryPath()
    {
        // The second call fails the same way, not with an error left over from the first.
        for (int call = 0; call < 2; call++)
        {
            DllNotFoundException ex = Assert.Throws<DllNotFoundException>(() => HtmlConverter.Convert("<p>hi</p>"));
            Assert.Contains(NativeMethods.LibraryPathEnvVar, ex.Message, StringComparison.Ordinal);
        }
    }

    internal static void ProbeUnsetLibraryPath()
    {
        DllNotFoundException ex = Assert.Throws<DllNotFoundException>(() => HtmlConverter.Convert("<p>hi</p>"));
        Assert.Contains(NativeMethods.LibraryPathEnvVar, ex.Message, StringComparison.Ordinal);
        // The runtime's own search ran too, and its reason is kept.
        DllNotFoundException reason = Assert.IsType<DllNotFoundException>(ex.InnerException);
        Assert.Contains(reason.Message, ex.Message, StringComparison.Ordinal);
    }

    internal static ProcessStartInfo CreateChildProbeProcess(string probeName)
    {
        string testDll = typeof(LibraryLoadTests).Assembly.Location;
        string apphost = Path.ChangeExtension(testDll, OperatingSystem.IsWindows() ? ".exe" : null);

        var psi = new ProcessStartInfo
        {
            RedirectStandardOutput = true,
            RedirectStandardError = true,
            UseShellExecute = false,
        };

        if (File.Exists(apphost))
        {
            psi.FileName = apphost;
        }
        else
        {
            string? dotnetRoot = Environment.GetEnvironmentVariable("DOTNET_ROOT");
            string dotnetName = OperatingSystem.IsWindows() ? "dotnet.exe" : "dotnet";
            psi.FileName = !string.IsNullOrEmpty(dotnetRoot)
                ? Path.Combine(dotnetRoot, dotnetName)
                : dotnetName;
            psi.ArgumentList.Add("exec");
            psi.ArgumentList.Add(testDll);
        }

        psi.ArgumentList.Add("--child-probe");
        psi.ArgumentList.Add(probeName);
        return psi;
    }

    private static (int ExitCode, string Output) RunLoadProbe(string probeName, string? libraryPathValue)
    {
        ProcessStartInfo psi = CreateChildProbeProcess(probeName);
        if (libraryPathValue is null)
        {
            psi.Environment.Remove(NativeMethods.LibraryPathEnvVar);
        }
        else
        {
            psi.Environment[NativeMethods.LibraryPathEnvVar] = libraryPathValue;
        }

        return RunChild(psi);
    }

    /// <summary>
    /// Runs a child probe: both streams read at once, so neither fills its pipe, and killed after
    /// two minutes, so a probe that hangs fails instead of stopping the test run.
    /// </summary>
    internal static (int ExitCode, string Output) RunChild(ProcessStartInfo psi)
    {
        using Process process = Process.Start(psi) ?? throw new InvalidOperationException("Failed to start child process.");
        Task<string> stdout = process.StandardOutput.ReadToEndAsync();
        Task<string> stderr = process.StandardError.ReadToEndAsync();
        if (!process.WaitForExit(TimeSpan.FromMinutes(2)))
        {
            process.Kill(entireProcessTree: true);
            process.WaitForExit();
            return (-1, $"the probe did not finish in two minutes\n{stdout.Result}{stderr.Result}");
        }

        process.WaitForExit(); // The streams' end too.
        return (process.ExitCode, stdout.Result + stderr.Result);
    }
}
