package com.oxylabs.htmltomarkdown;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertTrue;

import com.fasterxml.jackson.databind.JsonNode;
import java.io.IOException;
import java.net.InetAddress;
import java.net.ServerSocket;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import org.junit.jupiter.api.Test;

/**
 * Fetching through a local stand-in for the Oxylabs Web API ({@code OXYLABS_BASE_URL}), each case
 * in a child JVM with its own environment. Nothing here reaches a real service or reads a real key.
 */
class FetchTest {
    private static final String REFUSED =
            "{\"status\":401,\"title\":\"UNAUTHORIZED\",\"detail\":\"Bad key " + Probe.KEY + " rejected.\"}";

    @Test
    void convertUrlFetchesAndConverts() throws Exception {
        try (StandIn standIn = new StandIn().page(Probe.ARTICLE)) {
            run("convert-url", standIn.baseUrl());
            List<JsonNode> requests = standIn.requests();
            assertEquals(1, requests.size());
            assertEquals("https://example.com/wing", requests.get(0).get("url").asText());
        }
    }

    @Test
    void theKeyComesFromTheEnvironmentAndFetchSettingsAreSent() throws Exception {
        try (StandIn standIn = new StandIn().page(Probe.ARTICLE)) {
            run("env-key", standIn.baseUrl(), "OXYLABS_WEB_API_KEY", Probe.KEY);
            JsonNode request = standIn.requests().get(0);
            assertTrue(request.get("run_js").asBoolean());
            assertEquals("DE", request.get("location").asText());
        }
    }

    @Test
    void withoutAKeyNothingIsFetched() throws Exception {
        try (StandIn standIn = new StandIn()) {
            run("no-key", standIn.baseUrl());
            assertEquals(0, standIn.requests().size());
        }
    }

    @Test
    void anInvalidKeyIsRefusedAndNeverShown() throws Exception {
        try (StandIn standIn = new StandIn()) {
            run("invalid-key", standIn.baseUrl(), "OXYLABS_WEB_API_KEY", Probe.KEY);
            assertEquals(0, standIn.requests().size());
        }
    }

    @Test
    void anApiErrorKeepsItsHttpStatus() throws Exception {
        try (StandIn standIn = new StandIn().status(401, REFUSED, 0).status(401, REFUSED, 0)) {
            run("api-error", standIn.baseUrl());
            assertEquals(2, standIn.requests().size());
        }
    }

    @Test
    void aSlowAnswerTimesOut() throws Exception {
        try (StandIn standIn = new StandIn().status(200, "{}", 3000)) {
            run("timeout", standIn.baseUrl(), "HTM_OXYLABS_TIMEOUT_SECS", "1");
        }
    }

    @Test
    void aClosedPortIsANetworkError() throws Exception {
        int port;
        try (ServerSocket socket = new ServerSocket(0, 1, InetAddress.getLoopbackAddress())) {
            port = socket.getLocalPort();
        }
        run("network-error", "http://127.0.0.1:" + port);
    }

    @Test
    void theRequestLimitHolds() throws Exception {
        try (StandIn standIn = new StandIn().page(Probe.ARTICLE)) {
            run("rate-limit", standIn.baseUrl(), "HTM_OXYLABS_RATE_LIMIT", "1/1h");
            assertEquals(1, standIn.requests().size());
        }
    }

    @Test
    void aPageThatIsNotItsContentIsRefetched() throws Exception {
        try (StandIn standIn = new StandIn().page(Probe.ARTICLE).page(Probe.ARTICLE)) {
            run("refetch", standIn.baseUrl());
            assertEquals(2, standIn.requests().size());
        }
    }

    @Test
    void invalidOptionsOrUrlsMakeNoRequest() throws Exception {
        try (StandIn standIn = new StandIn()) {
            run("bad-options", standIn.baseUrl());
            assertEquals(0, standIn.requests().size());
        }
    }

    private static void run(String probe, String baseUrl, String... env) throws IOException, InterruptedException {
        Map<String, String> variables = new HashMap<>();
        variables.put("OXYLABS_BASE_URL", baseUrl);
        for (int i = 0; i < env.length; i += 2) {
            variables.put(env[i], env[i + 1]);
        }
        ChildJvm.Outcome outcome = ChildJvm.probe(probe, variables);
        assertEquals(0, outcome.exitCode(), probe + ":\n" + outcome.output());
        assertFalse(outcome.output().contains(Probe.KEY), outcome.output());
    }
}
