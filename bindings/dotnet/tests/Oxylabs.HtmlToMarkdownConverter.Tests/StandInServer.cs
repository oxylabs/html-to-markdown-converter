using System.Net;
using System.Net.Sockets;
using System.Text;
using System.Text.Json;

namespace Oxylabs.HtmlToMarkdownConverter.Tests;

internal sealed record ScriptedResponse(int StatusCode, string Body, TimeSpan Delay = default);

/// <summary>
/// Minimal loopback HTTP/1.1 stand-in for POST /v1/scrape used exclusively in local tests.
/// </summary>
internal sealed class StandInServer : IDisposable
{
    private readonly TcpListener _listener;
    private readonly Queue<Func<JsonElement, ScriptedResponse>> _responses = new();
    private readonly List<string> _bodies = [];
    private readonly Lock _lock = new();
    private readonly CancellationTokenSource _cts = new();
    private readonly Task _loopTask;

    public StandInServer()
    {
        _listener = new TcpListener(IPAddress.Loopback, 0);
        _listener.Start();
        int port = ((IPEndPoint)_listener.LocalEndpoint).Port;
        BaseUrl = $"http://127.0.0.1:{port}";
        _loopTask = Task.Run(AcceptLoopAsync);
    }

    public string BaseUrl { get; }

    public IReadOnlyList<string> RequestBodies
    {
        get
        {
            lock (_lock)
            {
                return [.. _bodies];
            }
        }
    }

    public void EnqueueHtml(string html, string requestId = "req-dotnet")
    {
        lock (_lock)
        {
            _responses.Enqueue(req =>
            {
                string url = req.TryGetProperty("url", out JsonElement u) ? u.GetString() ?? string.Empty : string.Empty;
                string json = JsonSerializer.Serialize(new
                {
                    results = new[]
                    {
                        new
                        {
                            html,
                            status_code = 200,
                            metadata = new { url },
                        },
                    },
                    metadata = new { request_id = requestId },
                });
                return new ScriptedResponse(200, json);
            });
        }
    }

    public void EnqueueStatus(int statusCode, string body, TimeSpan delay = default)
    {
        lock (_lock)
        {
            _responses.Enqueue(_ => new ScriptedResponse(statusCode, body, delay));
        }
    }

    private async Task AcceptLoopAsync()
    {
        try
        {
            while (!_cts.IsCancellationRequested)
            {
                TcpClient client = await _listener.AcceptTcpClientAsync(_cts.Token).ConfigureAwait(false);
                _ = Task.Run(() => HandleClientAsync(client), _cts.Token);
            }
        }
        catch (OperationCanceledException)
        {
        }
        catch (ObjectDisposedException)
        {
        }
        catch (SocketException)
        {
        }
    }

    private async Task HandleClientAsync(TcpClient client)
    {
        using (client)
        {
            try
            {
                using NetworkStream stream = client.GetStream();
                (string bodyText, JsonElement parsedBody) = await ReadRequestAsync(stream, _cts.Token).ConfigureAwait(false);

                ScriptedResponse response;
                lock (_lock)
                {
                    _bodies.Add(bodyText);
                    response = _responses.Count > 0
                        ? _responses.Dequeue()(parsedBody)
                        : new ScriptedResponse(500, "{}");
                }

                if (response.Delay > TimeSpan.Zero)
                {
                    await Task.Delay(response.Delay, _cts.Token).ConfigureAwait(false);
                }

                byte[] bodyBytes = Encoding.UTF8.GetBytes(response.Body);
                string header =
                    $"HTTP/1.1 {response.StatusCode} Answer\r\n" +
                    "Content-Type: application/json\r\n" +
                    $"Content-Length: {bodyBytes.Length}\r\n" +
                    "Connection: close\r\n\r\n";
                byte[] headerBytes = Encoding.ASCII.GetBytes(header);
                await stream.WriteAsync(headerBytes, _cts.Token).ConfigureAwait(false);
                await stream.WriteAsync(bodyBytes, _cts.Token).ConfigureAwait(false);
                await stream.FlushAsync(_cts.Token).ConfigureAwait(false);
            }
            catch (OperationCanceledException)
            {
            }
            catch (IOException)
            {
            }
            catch (SocketException)
            {
            }
        }
    }

    private static async Task<(string BodyText, JsonElement Parsed)> ReadRequestAsync(
        NetworkStream stream,
        CancellationToken ct)
    {
        using var headerBuf = new MemoryStream();
        byte[] single = new byte[1];
        int matchState = 0;
        while (matchState < 4)
        {
            int read = await stream.ReadAsync(single.AsMemory(0, 1), ct).ConfigureAwait(false);
            if (read == 0)
            {
                break;
            }

            byte b = single[0];
            headerBuf.WriteByte(b);
            matchState = (matchState, b) switch
            {
                (0, (byte)'\r') => 1,
                (1, (byte)'\n') => 2,
                (2, (byte)'\r') => 3,
                (3, (byte)'\n') => 4,
                (_, (byte)'\r') => 1,
                _ => 0,
            };
        }

        string headers = Encoding.ASCII.GetString(headerBuf.ToArray());
        int contentLength = 0;
        foreach (string line in headers.Split("\r\n", StringSplitOptions.RemoveEmptyEntries))
        {
            int colon = line.IndexOf(':', StringComparison.Ordinal);
            if (colon > 0 && line[..colon].Equals("content-length", StringComparison.OrdinalIgnoreCase))
            {
                contentLength = int.Parse(line[(colon + 1)..].Trim(), System.Globalization.CultureInfo.InvariantCulture);
            }
        }

        byte[] bodyBytes = new byte[contentLength];
        int offset = 0;
        while (offset < contentLength)
        {
            int read = await stream.ReadAsync(bodyBytes.AsMemory(offset, contentLength - offset), ct).ConfigureAwait(false);
            if (read == 0)
            {
                break;
            }

            offset += read;
        }

        string bodyText = Encoding.UTF8.GetString(bodyBytes, 0, offset);
        using JsonDocument doc = JsonDocument.Parse(bodyText.Length == 0 ? "{}" : bodyText);
        return (bodyText, doc.RootElement.Clone());
    }

    public void Dispose()
    {
        _cts.Cancel();
        _listener.Stop();
        try
        {
            _loopTask.Wait(TimeSpan.FromSeconds(2));
        }
        catch (AggregateException)
        {
        }

        _cts.Dispose();
    }
}
