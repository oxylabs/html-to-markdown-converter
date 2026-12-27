---
title: "503 Service Unavailable | Example Blog"
description: "What the 503 status means and what to do about it."
---

# 503 Service Unavailable

A server answers with 503 when it cannot handle the request for now: it is overloaded, or down for maintenance. The status says the problem is temporary.

A good 503 answer carries a Retry-After header that says when to try again. Clients that respect it wait before the next request instead of making the load worse.

If your own site returns 503, check the load on the server and the logs of the application first.
