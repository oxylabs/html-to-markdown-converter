namespace Oxylabs.HtmlToMarkdownConverter.Tests;

internal static class TestProgram
{
    public static int Main(string[] args)
    {
        if (args.Length == 2 && string.Equals(args[0], "--child-probe", StringComparison.Ordinal))
        {
            return RunChildProbe(args[1]);
        }

        if (args.Any(static arg => arg is "-automated" or "@@"))
        {
            return Xunit.Runner.InProc.SystemConsole.ConsoleRunner.Run(args).GetAwaiter().GetResult();
        }

        return Xunit.MicrosoftTestingPlatform.TestPlatformTestFramework
            .RunAsync(args, Oxylabs.HtmlToMarkdownConverter.Tests.SelfRegisteredExtensions.AddSelfRegisteredExtensions)
            .GetAwaiter()
            .GetResult();
    }

    private static int RunChildProbe(string name)
    {
        try
        {
            Action probe = name switch
            {
                "load-bad-path" => LibraryLoadTests.ProbeBadLibraryPath,
                "load-unset-path" => LibraryLoadTests.ProbeUnsetLibraryPath,
                "load-path-changed" => LibraryLoadTests.ProbeLibraryPathChangedAfterLoading,
                "fetch-convert-url" => FetchTests.ProbeConvertUrlFetches,
                "fetch-env-key" => FetchTests.ProbeConvertUrlEnvKeyAndOptions,
                "fetch-no-key" => FetchTests.ProbeConvertUrlWithoutKey,
                "fetch-invalid-key" => FetchTests.ProbeInvalidExplicitApiKey,
                "fetch-api-error" => FetchTests.ProbeApiError,
                "fetch-timeout" => FetchTests.ProbeTimeout,
                "fetch-network-error" => FetchTests.ProbeNetworkError,
                "fetch-rate-limit" => FetchTests.ProbeRateLimit,
                "fetch-refetch-flow" => FetchTests.ProbeRefetchFlow,
                "fetch-bad-options" => FetchTests.ProbeBadOptionsOrUrl,
                _ => throw new InvalidOperationException($"Unknown child probe '{name}'."),
            };

            probe();
            return 0;
        }
        catch (Exception ex)
        {
            Console.Error.WriteLine(ex.ToString());
            return 1;
        }
    }
}
