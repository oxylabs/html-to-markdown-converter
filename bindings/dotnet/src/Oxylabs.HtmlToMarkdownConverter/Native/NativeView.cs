using System.Collections.ObjectModel;
using System.Runtime.InteropServices;
using System.Text;
using System.Text.Json;

namespace Oxylabs.HtmlToMarkdownConverter.Native;

// The structs of htm.h (ABI version 2): every member is 8 or 16 bytes, so the sequential layout
// has no padding. They are read in place through pointers into the result.

/// <summary><c>htm_str</c>: UTF-8, not NUL-terminated; <c>Ptr</c> is null only for an absent value.</summary>
[StructLayout(LayoutKind.Sequential)]
internal unsafe struct HtmStr
{
    public byte* Ptr;
    public nuint Len;
}

/// <summary><c>htm_property</c>: an Open Graph property and its values.</summary>
[StructLayout(LayoutKind.Sequential)]
internal unsafe struct HtmProperty
{
    public HtmStr Name;
    public HtmStr* Values;
    public nuint ValuesLen;
}

/// <summary><c>htm_reason</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct HtmReason
{
    public HtmStr Code;
    public HtmStr Detail;
}

/// <summary><c>htm_warning</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct HtmWarning
{
    public HtmStr Code;
    public HtmStr Message;
    public ulong Count;
}

/// <summary><c>htm_view</c>: a finished conversion, owned by its result.</summary>
[StructLayout(LayoutKind.Sequential)]
internal unsafe struct HtmView
{
    public ulong SchemaVersion;
    public HtmStr Mode;
    public HtmStr Markdown;
    public HtmStr Title;
    public HtmStr Description;
    public HtmStr Language;
    public HtmStr CanonicalUrl;
    public HtmStr Url;
    public HtmProperty* OpenGraph;
    public nuint OpenGraphLen;
    public HtmStr* JsonLd;
    public nuint JsonLdLen;
    public HtmStr Verdict;
    public ulong Refetch;
    public ulong VisibleTextChars;
    public HtmReason* Reasons;
    public nuint ReasonsLen;
    public HtmWarning* Warnings;
    public nuint WarningsLen;
    public ulong Truncated;
    public HtmStr SourceKind;
    public HtmStr SourceFinalUrl;
    public HtmStr SourceRequestId;
    public ulong SourceRequests;
    public ulong HasTokenCount;
    public ulong TokenCount;
    public HtmStr Tokenizer;
}

/// <summary>Copies a result's view into the public result types.</summary>
internal static unsafe class NativeView
{
    /// <summary>The result of a successful conversion; it keeps <paramref name="handle"/> for <see cref="ConversionResult.ToJson"/>.</summary>
    internal static ConversionResult ToResult(SafeHtmResultHandle handle)
    {
        bool addedRef = false;
        try
        {
            handle.DangerousAddRef(ref addedRef);
            HtmView* view = NativeMethods.ResultView(handle);
            if (view is null)
            {
                throw new ConversionException(ErrorCode.InternalError, "The native converter succeeded but returned no result view.");
            }

            return new ConversionResult(
                schemaVersion: (int)view->SchemaVersion,
                markdown: Text(view->Markdown),
                mode: ParseMode(view->Mode),
                metadata: new PageMetadata(
                    title: OptionalText(view->Title),
                    description: OptionalText(view->Description),
                    language: OptionalText(view->Language),
                    canonicalUrl: OptionalText(view->CanonicalUrl),
                    url: OptionalText(view->Url),
                    openGraph: OpenGraph(view->OpenGraph, view->OpenGraphLen),
                    jsonLd: JsonLd(view->JsonLd, view->JsonLdLen)),
                signals: new PageSignals(
                    verdict: ParseVerdict(view->Verdict),
                    refetch: view->Refetch != 0,
                    visibleTextChars: (long)view->VisibleTextChars,
                    reasons: Reasons(view->Reasons, view->ReasonsLen)),
                warnings: Warnings(view->Warnings, view->WarningsLen),
                tokenCount: view->HasTokenCount != 0 ? (long)view->TokenCount : null,
                tokenizer: OptionalText(view->Tokenizer),
                truncated: view->Truncated != 0,
                source: new ConversionSource(
                    Kind: ParseSourceKind(view->SourceKind),
                    FinalUrl: OptionalText(view->SourceFinalUrl),
                    RequestId: OptionalText(view->SourceRequestId),
                    Requests: (int)view->SourceRequests),
                handle: handle);
        }
        finally
        {
            if (addedRef)
            {
                handle.DangerousRelease();
            }
        }
    }

    /// <summary>The result's canonical JSON, written by the C library.</summary>
    internal static string Json(SafeHtmResultHandle handle)
    {
        bool addedRef = false;
        try
        {
            handle.DangerousAddRef(ref addedRef);
            byte* json = NativeMethods.ResultJson(handle, out nuint length);
            if (json is null)
            {
                throw new ConversionException(ErrorCode.InternalError, "The native converter returned no result JSON.");
            }

            return Encoding.UTF8.GetString(json, Length(length));
        }
        finally
        {
            if (addedRef)
            {
                handle.DangerousRelease();
            }
        }
    }

    private static ReadOnlySpan<byte> Bytes(HtmStr text) => new(text.Ptr, Length(text.Len));

    private static string Text(HtmStr text) => text.Len == 0 ? string.Empty : Encoding.UTF8.GetString(text.Ptr, Length(text.Len));

    private static string? OptionalText(HtmStr text) => text.Ptr is null ? null : Text(text);

    private static int Length(nuint length) => length <= int.MaxValue
        ? (int)length
        : throw new ConversionException(ErrorCode.InternalError, $"The native result holds a text of {length} bytes, more than a .NET string can hold.");

    private static ReadOnlyDictionary<string, IReadOnlyList<string>> OpenGraph(HtmProperty* properties, nuint count)
    {
        if (count == 0)
        {
            return ReadOnlyDictionary<string, IReadOnlyList<string>>.Empty;
        }

        var openGraph = new Dictionary<string, IReadOnlyList<string>>(Length(count), StringComparer.Ordinal);
        for (nuint i = 0; i < count; i++)
        {
            HtmProperty* property = &properties[i];
            IReadOnlyList<string> values = ReadOnlyCollection<string>.Empty;
            if (property->ValuesLen != 0)
            {
                string[] list = new string[Length(property->ValuesLen)];
                for (int j = 0; j < list.Length; j++)
                {
                    list[j] = Text(property->Values[j]);
                }

                values = Array.AsReadOnly(list);
            }

            openGraph[Text(property->Name)] = values;
        }

        return openGraph.AsReadOnly();
    }

    private static ReadOnlyCollection<JsonElement> JsonLd(HtmStr* blocks, nuint count)
    {
        if (count == 0)
        {
            return ReadOnlyCollection<JsonElement>.Empty;
        }

        // The core keeps only blocks nested at most 64 deep, System.Text.Json's default limit.
        var list = new JsonElement[Length(count)];
        try
        {
            for (int i = 0; i < list.Length; i++)
            {
                list[i] = JsonElement.Parse(Bytes(blocks[i]));
            }
        }
        catch (JsonException e)
        {
            throw new ConversionException(ErrorCode.InternalError, $"A JSON-LD block in the native result could not be read: {e.Message}", innerException: e);
        }

        return Array.AsReadOnly(list);
    }

    private static ReadOnlyCollection<SignalReason> Reasons(HtmReason* reasons, nuint count)
    {
        if (count == 0)
        {
            return ReadOnlyCollection<SignalReason>.Empty;
        }

        var list = new SignalReason[Length(count)];
        for (int i = 0; i < list.Length; i++)
        {
            list[i] = new SignalReason(Text(reasons[i].Code), Text(reasons[i].Detail));
        }

        return Array.AsReadOnly(list);
    }

    private static ReadOnlyCollection<ConversionWarning> Warnings(HtmWarning* warnings, nuint count)
    {
        if (count == 0)
        {
            return ReadOnlyCollection<ConversionWarning>.Empty;
        }

        var list = new ConversionWarning[Length(count)];
        for (int i = 0; i < list.Length; i++)
        {
            list[i] = new ConversionWarning(Text(warnings[i].Code), Text(warnings[i].Message), (long)warnings[i].Count);
        }

        return Array.AsReadOnly(list);
    }

    private static Mode ParseMode(HtmStr text)
    {
        ReadOnlySpan<byte> value = Bytes(text);
        return value.SequenceEqual("llm"u8) ? Mode.Llm
            : value.SequenceEqual("full"u8) ? Mode.Full
            : throw Unknown("mode", value);
    }

    private static Verdict ParseVerdict(HtmStr text)
    {
        ReadOnlySpan<byte> value = Bytes(text);
        return value.SequenceEqual("ok"u8) ? Verdict.Ok
            : value.SequenceEqual("thin"u8) ? Verdict.Thin
            : value.SequenceEqual("empty"u8) ? Verdict.Empty
            : value.SequenceEqual("js_shell"u8) ? Verdict.JsShell
            : value.SequenceEqual("challenge"u8) ? Verdict.Challenge
            : value.SequenceEqual("access_denied"u8) ? Verdict.AccessDenied
            : value.SequenceEqual("rate_limited"u8) ? Verdict.RateLimited
            : value.SequenceEqual("error_page"u8) ? Verdict.ErrorPage
            : throw Unknown("verdict", value);
    }

    private static SourceKind ParseSourceKind(HtmStr text)
    {
        ReadOnlySpan<byte> value = Bytes(text);
        return value.SequenceEqual("input"u8) ? SourceKind.Input
            : value.SequenceEqual("oxylabs"u8) ? SourceKind.Oxylabs
            : throw Unknown("source kind", value);
    }

    private static ConversionException Unknown(string what, ReadOnlySpan<byte> value) =>
        new(ErrorCode.InternalError, $"Unknown {what} '{Encoding.UTF8.GetString(value)}' in native result.");
}
