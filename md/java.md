# `trace` — A Java Developer's Guide 🚀

**TL;DR**: `trace` is like having a smarter, searchable version of `tail -f` built right into your terminal. If you spend time watching Tomcat logs, Spring Boot logs, or microservice logs — this will make your life noticeably better.

---

## The Problem You Already Know

As a Java dev, you've probably done this a hundred times:

```bash
tail -f /var/log/tomcat/catalina.out
```

And you get a wall of text scrolling past like:

```
INFO  2024-03-13 12:01:22 [http-nio-8080-exec-1] o.s.w.s.DispatcherServlet - Completed 200 OK
INFO  2024-03-13 12:01:22 [http-nio-8080-exec-2] o.s.w.s.DispatcherServlet - Completed 200 OK
INFO  2024-03-13 12:01:22 [http-nio-8080-exec-3] o.s.w.s.DispatcherServlet - Completed 200 OK
ERROR 2024-03-13 12:01:23 [http-nio-8080-exec-4] c.e.UserService - DB connection failed
INFO  2024-03-13 12:01:23 [http-nio-8080-exec-5] o.s.w.s.DispatcherServlet - Completed 200 OK
```

The ERROR just flew past. You missed it. You can't scroll back. You can't search. You can't pause.

**`trace` fixes all of this.**

---

## What `trace` Actually Does (Plain English)

Think of it as `tail -f` + `grep` + a proper UI, all in one:

| What you need | Old way | With `trace` |
|---|---|---|
| Watch logs live | `tail -f catalina.out` | `trace --file catalina.out` |
| Find only ERRORs | `tail -f \| grep ERROR` | Press `/` then type `ERROR` |
| Pause to read | Impossible | Press `p` |
| Scroll back up | Impossible | Press `↑` or `k` |
| See full JSON log | Squint at one line | Press `↑↓` → Inspector pane shows it pretty-printed |
| Stop repeated spam | 500 identical lines | Auto-collapsed as `×500` |

---

## Installation (You Already Did This)

```bash
cd ~/Downloads/cli
cargo build --release

# Optional: install globally so you can use it anywhere
sudo cp target/release/trace /usr/local/bin/trace
```

After the global install, you can just type `trace` from any folder.

---

## Your Daily Java/Tomcat Workflows

### 1. Watching Tomcat logs

```bash
# Catalina main log
trace --file /var/log/tomcat9/catalina.out

# Or wherever your Tomcat logs live:
trace --file /opt/tomcat/logs/catalina.out
trace --file /usr/share/tomcat9/logs/catalina.out

# Find your log path first:
find / -name "catalina.out" 2>/dev/null
```

### 2. Watching Spring Boot logs

```bash
# If your app writes to a file
trace --file /var/log/myapp/spring.log

# If you're running it in the terminal, pipe it:
java -jar myapp.jar | trace

# With Maven
mvn spring-boot:run | trace

# With Gradle
./gradlew bootRun | trace
```

### 3. Watching multiple log files at once

```bash
# Merge logs from two services into one trace session
tail -f service-a.log service-b.log | trace
```

### 4. Watching Docker container logs (Spring Boot in Docker)

```bash
docker logs -f my-spring-container | trace
docker-compose logs -f api | trace
```

### 5. Read an existing log file (no tail, just analyse)

```bash
trace --file app.log --no-tail
```

---

## The TUI Controls — Cheat Sheet

Once `trace` is running, here's what you can do:

```
KEY             ACTION
──────────────────────────────────────────
↑ / k           Scroll up one line
↓ / j           Scroll down one line
PgUp / u        Jump up 20 lines
PgDn / d        Jump down 20 lines
g               Go to very top (oldest log)
G               Go to bottom (latest log, resume auto-scroll)

/               Open search bar (type regex or plain text)
Enter           Apply the filter
Esc             Clear filter, go back to all logs

p or Space      Pause / unpause live feed
q or Ctrl+C     Quit (terminal is always restored cleanly)
```

---

## The Search Feature — This Is The Big One

Press `/` to open the search bar. You can type:

```
ERROR                   → show only error lines
NullPointerException    → find NPEs instantly
OutOfMemory             → find OOM errors
UserService             → logs from one class only
DB|database|connection  → multiple keywords (regex OR)
WARN|ERROR              → warnings and errors only
```

**Example workflow when something breaks:**

1. Your app starts throwing errors
2. Open `trace --file catalina.out`
3. Press `/` and type `ERROR`
4. Only error lines appear
5. Press `↑` to select one
6. Bottom Inspector pane shows the full log entry — JSON fields, stack trace, everything
7. Press `Esc` to go back to all logs

---

## JSON Logs (Spring Boot with Logstash/Logback)

If your Spring Boot app uses structured JSON logging (common in microservices), `trace` understands it natively.

**Your `logback-spring.xml` might produce:**
```json
{"@timestamp":"2024-03-13T12:01:22","level":"ERROR","logger":"c.e.UserService","message":"DB connection failed","thread":"http-nio-8080-exec-4","traceId":"abc123"}
```

In `trace`, this shows as a clean row in the feed. Select it with `↑↓` and the **Inspector pane** breaks it out like:

```
  level      ERROR
  timestamp  12:01:22
  message    DB connection failed
  ─── fields ────────────────────
    logger:   c.e.UserService
    thread:   http-nio-8080-exec-4
    traceId:  abc123
```

No more manually parsing JSON on one line.

---

## Real Example: Debugging a Production Issue

**Scenario**: Users are reporting 500 errors on the `/checkout` endpoint.

```bash
# Step 1: Open your log
trace --file /opt/tomcat/logs/catalina.out

# Step 2: Filter to only errors
# Press / then type:
ERROR.*checkout

# Step 3: Scroll through the filtered results with ↑↓
# Step 4: Select an error line → Inspector shows the full details
# Step 5: See the root cause (e.g. NullPointerException in CheckoutService.java:142)
# Step 6: Press Esc to clear the filter and go back to live view
```

Total time: 30 seconds. With plain `tail -f | grep`, you'd be piping through multiple greps and losing context.

---

## Is It Worth It? Honest Answer.

**Yes, if you:**
- Tail logs daily and lose errors in the scroll
- Work with JSON/structured logs from Spring Boot, ELK, etc.
- Debug microservices where logs come from multiple places
- Want to filter logs without restarting your tail command

**Stick with `tail -f` if you:**
- Only glance at logs occasionally
- Work on a remote server where installing a binary is a hassle
- Just need a one-off `grep`

**The biggest win**: you stop losing logs in the scroll. The deduplication alone (collapsing 500 identical `DispatcherServlet - Completed 200 OK` lines into one entry with `×500`) makes ERROR lines impossible to miss.

---

## Quick Reference Card

```bash
# === INSTALLATION ===
cd ~/Downloads/cli && cargo build --release
sudo cp target/release/trace /usr/local/bin/trace

# === DAILY USE ===
trace --file /path/to/app.log              # tail a file
java -jar myapp.jar | trace                # pipe from Java app
mvn spring-boot:run | trace                # pipe from Maven
docker logs -f container | trace           # pipe from Docker
tail -f a.log b.log | trace                # watch multiple files
trace --file app.log --no-tail             # read whole file, no tail

# === INSIDE TRACE ===
/ERROR          search for errors
/NPE|OOM        search for NPE or OOM
Esc             clear filter
p               pause/resume
↑↓              navigate + inspect
G               jump to latest
q               quit
```

---

*Built with Rust · ratatui TUI · tokio async · zero dependencies at runtime*