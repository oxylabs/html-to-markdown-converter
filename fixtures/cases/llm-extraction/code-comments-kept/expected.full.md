# Retry a request

Wait a little longer after each failed attempt, so a busy server has time to recover before the next request arrives.

```js
let delay = 100; // milliseconds before the first retry
/* Double the delay after each failure,
   up to a ceiling of ten seconds. */
delay = Math.min(delay * 2, 10000);
javascript
```

Inline code keeps its comments too: `# retries` is a shell comment.

Stop after five attempts and report the last error to the caller.
