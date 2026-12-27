<?php

/*
 * The router of a stand-in for the Web API, run by `php -S` on 127.0.0.1. It answers
 * POST /v1/scrape from the list in HTM_STANDIN_DIR/answers.json, one answer per request in turn,
 * and keeps each request body as HTM_STANDIN_DIR/request-<n>.json.
 */

declare(strict_types=1);

$dir = (string) getenv('HTM_STANDIN_DIR');
$body = (string) file_get_contents('php://input');

$countFile = $dir . '/count';
$index = is_file($countFile) ? (int) file_get_contents($countFile) : 0;
file_put_contents($countFile, (string) ($index + 1));
file_put_contents(sprintf('%s/request-%d.json', $dir, $index), $body);

/** @var list<array{html?: string, status?: int, body?: string, delay?: int}> $answers */
$answers = json_decode((string) file_get_contents($dir . '/answers.json'), true, flags: JSON_THROW_ON_ERROR);
$answer = $answers[$index] ?? ['status' => 500, 'body' => '{}'];

if (isset($answer['delay'])) {
    sleep($answer['delay']);
}

header('Content-Type: application/json');
if (isset($answer['html'])) {
    /** @var array{url?: string} $request */
    $request = json_decode($body, true, flags: JSON_THROW_ON_ERROR);
    echo json_encode([
        'results' => [[
            'html' => $answer['html'],
            'status_code' => 200,
            'metadata' => ['url' => $request['url'] ?? ''],
        ]],
        'metadata' => ['request_id' => 'req-php'],
    ], JSON_THROW_ON_ERROR);

    return true;
}

http_response_code($answer['status'] ?? 500);
echo $answer['body'] ?? '{}';

return true;
