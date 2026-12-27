#!/usr/bin/env bash
# Builds two small, realistic repositories for trying jk by hand.
#
# usage: scripts/try-repo.sh [DIR]
#
#   DIR/orchard       branches, bookmarks, a stack, and two changes that conflict
#   DIR/orchard-tall  the same, plus a stack that is taller than the screen
#
# Run it again to start over. It only replaces directories that it made.
set -euo pipefail

root=${1:-"${TMPDIR:-/tmp}/jk-try"}
marker=.made-by-jk-try-repo
if [[ -e $root && ! -e $root/$marker ]]; then
  echo "$root exists and this script didn't make it. Choose another directory." >&2
  exit 1
fi
mkdir -p "$root"
root=$(cd "$root" && pwd)
touch "$root/$marker"
rm -rf "$root/orchard" "$root/orchard.git" "$root/orchard-tall" "$root/orchard-tall.git"

export JJ_CONFIG=/dev/null JJ_USER='Rae Field' JJ_EMAIL='rae@orchard.test'
export JJ_OP_USERNAME=rae JJ_OP_HOSTNAME=orchard.test
export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_SYSTEM=/dev/null

at() { export JJ_TIMESTAMP="2026-12-$1:00Z" JJ_OP_TIMESTAMP="2026-12-$1:00Z"; }

build() {
  local repo=$1 tall=${2:-}
  at 18T09:12
  jj git init --colocate "$repo"
  cd "$repo"
  jj config set --repo user.name 'Rae Field'
  jj config set --repo user.email rae@orchard.test
  jj config set --repo signing.behavior drop
  mkdir -p src docs
  cat > src/queue.rs <<'R'
//! Webhook delivery queue.
use std::time::Duration;

pub struct Queue {
    pending: Vec<Job>,
    retries: u32,
}

impl Queue {
    pub fn push(&mut self, job: Job) {
        self.pending.push(job);
    }

    pub fn next(&mut self) -> Option<Job> {
        self.pending.pop()
    }

    fn delay(&self, _attempt: u32) -> Duration {
        Duration::from_secs(5)
    }
}
R
  printf 'use queue::Queue;\n\nfn main() {\n    let mut queue = Queue::default();\n    queue.run();\n}\n' > src/main.rs
  printf '# Orchard API\n\nDelivers webhooks.\n' > README.md
  jj describe -m 'Deliver webhooks from a queue'
  jj bookmark create main -r @

  at 19T11:40
  jj new -m 'Document the delivery guarantees'
  printf '\nAt least once, in order per endpoint.\n' >> README.md
  jj bookmark set main -r @
  git init -q --bare "$repo.git"
  jj git remote add origin "$repo.git"
  jj bookmark track main --remote=origin || true  # there is nothing to track yet
  jj git push --bookmark main

  if [[ -n $tall ]]; then
    for step in $(seq -w 1 24); do
      at "20T10:$step"
      if [[ $step == 01 ]]; then jj new main -m "Import endpoints, part $step"; else jj new -m "Import endpoints, part $step"; fi
      printf 'endpoint %s\n' "$step" > "docs/import-$step.md"
    done
    jj bookmark create import -r @
  fi

  # Conflicts with "Retry failed webhooks with backoff": both rewrite the same delay.
  at 20T16:20
  jj new main -m 'Wait a minute between retries'
  perl -0pi -e 's/from_secs\(5\)/from_secs(60)/' src/queue.rs
  jj bookmark create slow-retries -r @

  at 21T14:05
  jj new main -m 'Add an endpoint health page'
  mkdir -p docs
  printf '# Health\n\nOne row per endpoint.\n' > docs/health.md
  jj bookmark create health-page -r @
  at 22T10:21
  jj new -m 'Show the last failure on the health page'
  printf '\nThe last failure shows its status and time.\n' >> docs/health.md

  at 23T09:02
  jj new main -m 'Count attempts per job'
  perl -0pi -e 's/retries: u32,/retries: u32,\n    attempts: HashMap<JobId, u32>,/' src/queue.rs
  at 23T15:47
  jj new -m $'Retry failed webhooks with backoff\n\nA failed delivery used to wait five seconds, however often it had\nfailed. Double the wait each time, up to ten minutes.'
  perl -0pi -e '
    s/    fn delay\(&self, _attempt.*?\n    \}/    \/\/\/ Doubles the wait after each failure, up to `MAX_DELAY`.\n    fn delay(&self, attempt: u32) -> Duration {\n        let wait = BASE_DELAY * 2u32.saturating_pow(attempt);\n        wait.min(MAX_DELAY)\n    }/s;
    s/use std::time::Duration;\n/use std::collections::HashMap;\nuse std::time::Duration;\n\nconst BASE_DELAY: Duration = Duration::from_secs(5);\nconst MAX_DELAY: Duration = Duration::from_secs(600);\n/;
  ' src/queue.rs
  printf 'max_delay = "10m"\n' > orchard.toml
  printf '\nRetries back off from 5 seconds to 10 minutes.\n' >> README.md
  jj bookmark create retry-backoff -r @
  at 24T16:30
  jj new -m $'Keep the retry count across restarts\n\nThe count lived in `Queue`, so a restart lost it. Save each job before\nit runs.\n\nCo-authored-by: Sam Pike <sam@orchard.test>'
  perl -0pi -e 's/self.pending.pop\(\)/let job = self.pending.pop()?;\n        self.store.save(&job);\n        Some(job)/' src/queue.rs
  at 26T10:15
  jj new
  mkdir -p docs
  printf '# Pausing\n\nTODO: pause an endpoint.\n' > docs/pausing.md
  jj status
}

# In the background, so that `set -e` still stops a build at its first failure.
build "$root/orchard" > "$root/orchard.log" 2>&1 &
first=$!
build "$root/orchard-tall" tall > "$root/orchard-tall.log" 2>&1 &
second=$!
wait "$first" || { tail -20 "$root/orchard.log" >&2; exit 1; }
wait "$second" || { tail -20 "$root/orchard-tall.log" >&2; exit 1; }

echo "$root/orchard"
echo "$root/orchard-tall"
