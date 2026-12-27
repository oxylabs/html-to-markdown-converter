package com.oxylabs.htmltomarkdown;

import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;
import com.sun.net.httpserver.HttpExchange;
import com.sun.net.httpserver.HttpServer;
import java.io.IOException;
import java.io.OutputStream;
import java.net.InetAddress;
import java.net.InetSocketAddress;
import java.nio.charset.StandardCharsets;
import java.util.ArrayDeque;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.Queue;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

/** A local stand-in for the Oxylabs Web API's {@code POST /v1/scrape}: answers in the order given. */
final class StandIn implements AutoCloseable {
    private static final ObjectMapper MAPPER = new ObjectMapper();

    private record Answer(int status, String body, long delayMillis, boolean page) {}

    private final HttpServer server;
    private final ExecutorService executor = Executors.newCachedThreadPool();
    private final Queue<Answer> answers = new ArrayDeque<>();
    private final List<JsonNode> requests = new ArrayList<>();

    StandIn() throws IOException {
        server = HttpServer.create(new InetSocketAddress(InetAddress.getLoopbackAddress(), 0), 0);
        server.createContext("/v1/scrape", this::handle);
        server.setExecutor(executor);
        server.start();
    }

    String baseUrl() {
        return "http://127.0.0.1:" + server.getAddress().getPort();
    }

    /** Answers the next request with this page, as fetched from the requested URL. */
    synchronized StandIn page(String html) {
        answers.add(new Answer(200, html, 0, true));
        return this;
    }

    /** Answers the next request with this status and body, after a delay. */
    synchronized StandIn status(int status, String body, long delayMillis) {
        answers.add(new Answer(status, body, delayMillis, false));
        return this;
    }

    synchronized List<JsonNode> requests() {
        return List.copyOf(requests);
    }

    private void handle(HttpExchange exchange) throws IOException {
        JsonNode request = MAPPER.readTree(exchange.getRequestBody().readAllBytes());
        Answer answer;
        synchronized (this) {
            requests.add(request);
            answer = answers.poll();
        }
        if (answer == null) {
            answer = new Answer(500, "{}", 0, false);
        }
        String body = answer.body();
        if (answer.page()) {
            body = MAPPER.writeValueAsString(Map.of(
                    "results", List.of(Map.of(
                            "html", answer.body(),
                            "status_code", 200,
                            "metadata", Map.of("url", request.path("url").asText()))),
                    "metadata", Map.of("request_id", "req-java")));
        }
        try {
            Thread.sleep(answer.delayMillis());
            byte[] bytes = body.getBytes(StandardCharsets.UTF_8);
            exchange.getResponseHeaders().set("Content-Type", "application/json");
            exchange.sendResponseHeaders(answer.status(), bytes.length);
            try (OutputStream out = exchange.getResponseBody()) {
                out.write(bytes);
            }
        } catch (InterruptedException | IOException e) {
            exchange.close(); // The client gave up.
        }
    }

    @Override
    public void close() {
        server.stop(0);
        executor.shutdownNow();
    }
}
