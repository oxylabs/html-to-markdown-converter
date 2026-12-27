<?php

declare(strict_types=1);

namespace Oxylabs\HtmlToMarkdown\Tests\Support;

use RuntimeException;

/**
 * A stand-in for the Web API on 127.0.0.1: `php -S` with standin-router.php, answering requests
 * in turn from a scripted list. Never a real service.
 */
final class StandIn
{
    public readonly string $baseUrl;

    /** @var resource */
    private $process;

    private readonly string $dir;

    /**
     * @param list<array{html?: string, status?: int, body?: string, delay?: int}> $answers
     */
    public function __construct(array $answers)
    {
        $this->dir = Workspace::create('standin');
        file_put_contents($this->dir . '/answers.json', json_encode($answers, JSON_THROW_ON_ERROR));

        $port = self::freePort();
        $this->baseUrl = "http://127.0.0.1:{$port}";
        $process = proc_open(
            [PHP_BINARY, '-n', '-S', "127.0.0.1:{$port}", __DIR__ . '/standin-router.php'],
            [0 => ['pipe', 'r'], 1 => ['file', $this->dir . '/server.out', 'w'], 2 => ['file', $this->dir . '/server.log', 'w']],
            $pipes,
            $this->dir,
            // The whole environment: Windows needs SystemRoot and PATH for sockets.
            [...getenv(), 'HTM_STANDIN_DIR' => $this->dir],
        );
        if ($process === false) {
            throw new RuntimeException('cannot start the stand-in');
        }
        fclose($pipes[0]);
        $this->process = $process;

        $deadline = microtime(true) + 10;
        while (true) {
            $socket = @stream_socket_client("tcp://127.0.0.1:{$port}", $errno, $error, 0.2);
            if ($socket !== false) {
                fclose($socket);
                break;
            }
            if (microtime(true) > $deadline) {
                $this->stop();
                throw new RuntimeException("the stand-in did not start: {$error}");
            }
            usleep(20_000);
        }
    }

    /** A port on 127.0.0.1 that nothing listens on. */
    public static function freePort(): int
    {
        $server = stream_socket_server('tcp://127.0.0.1:0', $errno, $error);
        if ($server === false) {
            throw new RuntimeException("cannot find a free port: {$error}");
        }
        $name = (string) stream_socket_get_name($server, false);
        fclose($server);

        return (int) substr($name, (int) strrpos($name, ':') + 1);
    }

    /**
     * The request bodies received so far, decoded, in order.
     *
     * @return list<array<string, mixed>>
     */
    public function requests(): array
    {
        $requests = [];
        for ($index = 0; is_file($file = "{$this->dir}/request-{$index}.json"); $index++) {
            /** @var array<string, mixed> $request */
            $request = json_decode((string) file_get_contents($file), true, flags: JSON_THROW_ON_ERROR);
            $requests[] = $request;
        }

        return $requests;
    }

    public function stop(): void
    {
        if (proc_get_status($this->process)['running']) {
            proc_terminate($this->process);
        }
        proc_close($this->process);
    }
}
