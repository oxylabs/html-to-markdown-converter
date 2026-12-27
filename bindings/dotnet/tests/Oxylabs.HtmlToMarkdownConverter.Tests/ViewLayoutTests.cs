using System.Runtime.InteropServices;
using Oxylabs.HtmlToMarkdownConverter.Native;
using Xunit;

namespace Oxylabs.HtmlToMarkdownConverter.Tests;

/// <summary>The structs that read htm_result_view have the layout of htm.h (ABI version 2, 64-bit).</summary>
public sealed class ViewLayoutTests
{
    [Fact]
    public void TextPropertyReasonAndWarningHaveTheCLayout()
    {
        Assert.Equal(16, Marshal.SizeOf<HtmStr>());
        Assert.Equal(0, Offset<HtmStr>(nameof(HtmStr.Ptr)));
        Assert.Equal(8, Offset<HtmStr>(nameof(HtmStr.Len)));

        Assert.Equal(32, Marshal.SizeOf<HtmProperty>());
        Assert.Equal(0, Offset<HtmProperty>(nameof(HtmProperty.Name)));
        Assert.Equal(16, Offset<HtmProperty>(nameof(HtmProperty.Values)));
        Assert.Equal(24, Offset<HtmProperty>(nameof(HtmProperty.ValuesLen)));

        Assert.Equal(32, Marshal.SizeOf<HtmReason>());
        Assert.Equal(0, Offset<HtmReason>(nameof(HtmReason.Code)));
        Assert.Equal(16, Offset<HtmReason>(nameof(HtmReason.Detail)));

        Assert.Equal(40, Marshal.SizeOf<HtmWarning>());
        Assert.Equal(0, Offset<HtmWarning>(nameof(HtmWarning.Code)));
        Assert.Equal(16, Offset<HtmWarning>(nameof(HtmWarning.Message)));
        Assert.Equal(32, Offset<HtmWarning>(nameof(HtmWarning.Count)));
    }

    [Fact]
    public unsafe void ViewHasTheCLayout()
    {
        (string Field, int Offset)[] expected =
        [
            (nameof(HtmView.SchemaVersion), 0),
            (nameof(HtmView.Mode), 8),
            (nameof(HtmView.Markdown), 24),
            (nameof(HtmView.Title), 40),
            (nameof(HtmView.Description), 56),
            (nameof(HtmView.Language), 72),
            (nameof(HtmView.CanonicalUrl), 88),
            (nameof(HtmView.Url), 104),
            (nameof(HtmView.OpenGraph), 120),
            (nameof(HtmView.OpenGraphLen), 128),
            (nameof(HtmView.JsonLd), 136),
            (nameof(HtmView.JsonLdLen), 144),
            (nameof(HtmView.Verdict), 152),
            (nameof(HtmView.Refetch), 168),
            (nameof(HtmView.VisibleTextChars), 176),
            (nameof(HtmView.Reasons), 184),
            (nameof(HtmView.ReasonsLen), 192),
            (nameof(HtmView.Warnings), 200),
            (nameof(HtmView.WarningsLen), 208),
            (nameof(HtmView.Truncated), 216),
            (nameof(HtmView.SourceKind), 224),
            (nameof(HtmView.SourceFinalUrl), 240),
            (nameof(HtmView.SourceRequestId), 256),
            (nameof(HtmView.SourceRequests), 272),
            (nameof(HtmView.HasTokenCount), 280),
            (nameof(HtmView.TokenCount), 288),
            (nameof(HtmView.Tokenizer), 296),
        ];

        Assert.Equal(312, Marshal.SizeOf<HtmView>());
        Assert.Equal(312, sizeof(HtmView));
        Assert.Equal(expected.Length, typeof(HtmView).GetFields().Length);
        foreach ((string field, int offset) in expected)
        {
            Assert.True(offset == Offset<HtmView>(field), $"{field}: expected offset {offset}, got {Offset<HtmView>(field)}");
        }
    }

    private static int Offset<T>(string field) => (int)Marshal.OffsetOf<T>(field);
}
