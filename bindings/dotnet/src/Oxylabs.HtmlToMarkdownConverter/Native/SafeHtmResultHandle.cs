using System.Runtime.InteropServices;

namespace Oxylabs.HtmlToMarkdownConverter.Native;

/// <summary>
/// Owns a native <c>htm_result*</c> allocation and frees it via <c>htm_result_free</c>.
/// </summary>
internal sealed class SafeHtmResultHandle : SafeHandle
{
    public SafeHtmResultHandle()
        : base(IntPtr.Zero, ownsHandle: true)
    {
    }

    internal SafeHtmResultHandle(nint existingHandle, bool ownsHandle)
        : base(IntPtr.Zero, ownsHandle)
    {
        SetHandle(existingHandle);
    }

    public override bool IsInvalid => handle == IntPtr.Zero;

    protected override bool ReleaseHandle()
    {
        NativeMethods.ResultFree(handle);
        return true;
    }
}
