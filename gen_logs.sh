#!/usr/bin/env bash
# Demo log generator — pipes mixed JSON + plaintext logs to stdout

LEVELS=("trace" "debug" "info" "info" "info" "warn" "error" "fatal")
SERVICES=("api-gateway" "auth-service" "db-pool" "cache" "worker")
MESSAGES=(
  "Request received"
  "User authenticated"
  "Cache miss for key user:1234"
  "Database query took 234ms"
  "Connection timeout after 5000ms"
  "Rate limit exceeded for IP 192.168.1.1"
  "Panic: nil pointer dereference"
  "Health check passed"
  "Retrying request attempt 2/5"
  "Queue depth: 1024"
)

i=0
while true; do
  LEVEL=${LEVELS[$RANDOM % ${#LEVELS[@]}]}
  SVC=${SERVICES[$RANDOM % ${#SERVICES[@]}]}
  MSG=${MESSAGES[$RANDOM % ${#MESSAGES[@]}]}
  TS=$(date -u +%H:%M:%S)
  MS=$((RANDOM % 9999))
  
  if (( i % 3 == 0 )); then
    # JSON log
    echo "{\"level\":\"$LEVEL\",\"msg\":\"$MSG\",\"service\":\"$SVC\",\"time\":\"$(date -u +%Y-%m-%dT%H:%M:%SZ)\",\"latency_ms\":$MS}"
  else
    # Plaintext log
    echo "$TS [${LEVEL^^}] [$SVC] $MSG"
  fi

  # Random sleep 10-200ms
  sleep 0.$(printf '%03d' $((RANDOM % 200 + 10)))
  ((i++))
done
