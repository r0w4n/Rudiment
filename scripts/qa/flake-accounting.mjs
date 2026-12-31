// Report jobs that failed in an earlier attempt and passed in a later attempt
// of this exact GitHub Actions run. This is advisory accounting: it records a
// same-head rerun success without changing the required check's result.

export function recoveredJobs(attempts) {
  const byName = new Map();
  for (const attempt of [...attempts].sort((a, b) => a.attempt - b.attempt)) {
    for (const job of attempt.jobs ?? []) {
      if (typeof job.name !== 'string') continue;
      const history = byName.get(job.name) ?? [];
      history.push({ attempt: attempt.attempt, conclusion: job.conclusion });
      byName.set(job.name, history);
    }
  }

  return [...byName]
    .flatMap(([name, history]) => {
      const failed = history.find((entry) => entry.conclusion === 'failure');
      const recovered =
        failed && history.find((entry) => entry.attempt > failed.attempt && entry.conclusion === 'success');
      return recovered ? [{ name, failedAttempt: failed.attempt, passedAttempt: recovered.attempt }] : [];
    })
    .sort((a, b) => a.name.localeCompare(b.name));
}

function requiredEnv(env, name) {
  const value = env[name];
  if (!value) throw new Error(`Missing required environment variable ${name}.`);
  return value;
}

async function readAttemptJobs({ apiUrl, repository, runId, attempt, token, fetchImpl }) {
  const jobs = [];
  for (let page = 1; ; page += 1) {
    const url = new URL(`/repos/${repository}/actions/runs/${runId}/attempts/${attempt}/jobs`, apiUrl);
    url.searchParams.set('per_page', '100');
    url.searchParams.set('page', String(page));
    const response = await fetchImpl(url, {
      headers: {
        accept: 'application/vnd.github+json',
        authorization: `Bearer ${token}`,
        'x-github-api-version': '2022-11-28',
      },
    });
    if (!response.ok) throw new Error(`GitHub Actions API returned ${response.status} for attempt ${attempt}.`);
    const body = await response.json();
    if (!Array.isArray(body.jobs)) throw new Error(`GitHub Actions API returned no jobs for attempt ${attempt}.`);
    jobs.push(...body.jobs.map(({ name, conclusion }) => ({ name, conclusion })));
    if (body.jobs.length < 100) return jobs;
  }
}

export async function collectRunAttempts({ apiUrl, repository, runId, runAttempt, token, fetchImpl = fetch }) {
  if (!Number.isInteger(runAttempt) || runAttempt < 1) {
    throw new Error(`Invalid GitHub Actions run attempt ${JSON.stringify(runAttempt)}.`);
  }
  const attempts = [];
  for (let attempt = 1; attempt <= runAttempt; attempt += 1) {
    attempts.push({
      attempt,
      jobs: await readAttemptJobs({ apiUrl, repository, runId, attempt, token, fetchImpl }),
    });
  }
  return attempts;
}

export function formatSummary(attempts) {
  const recovered = recoveredJobs(attempts);
  if (recovered.length === 0)
    return '### Same-head retry accounting\nNo jobs failed and then passed on a later attempt of this run.\n';
  const rows = recovered.map(
    ({ name, failedAttempt, passedAttempt }) =>
      `| ${name.replaceAll('|', '\\|')} | ${failedAttempt} | ${passedAttempt} |`,
  );
  return [
    '### Same-head retry accounting',
    'The following jobs failed on an earlier attempt and passed on a later attempt of this same-head run:',
    '',
    '| Job | Failed attempt | Passed attempt |',
    '| --- | ---: | ---: |',
    ...rows,
    '',
  ].join('\n');
}

export function formatUnavailable(error) {
  const message = String(error?.message ?? error)
    .replaceAll('\n', ' ')
    .replaceAll('|', '\\|');
  return `### Same-head retry accounting\nAccounting unavailable: ${message}\n`;
}

async function main(env = process.env, fetchImpl = fetch) {
  const attempts = await collectRunAttempts({
    apiUrl: env.GITHUB_API_URL || 'https://api.github.com',
    repository: requiredEnv(env, 'GITHUB_REPOSITORY'),
    runId: requiredEnv(env, 'GITHUB_RUN_ID'),
    runAttempt: Number(requiredEnv(env, 'GITHUB_RUN_ATTEMPT')),
    token: requiredEnv(env, 'GH_TOKEN'),
    fetchImpl,
  });
  const summary = formatSummary(attempts);
  const summaryPath = requiredEnv(env, 'GITHUB_STEP_SUMMARY');
  const { appendFileSync } = await import('node:fs');
  appendFileSync(summaryPath, `${summary}\n`);
  process.stdout.write(summary);
}

if (process.argv[1] && import.meta.url === new URL(`file://${process.argv[1]}`).href) {
  main().catch(async (error) => {
    const summary = formatUnavailable(error);
    process.stderr.write(summary);
    if (process.env.GITHUB_STEP_SUMMARY) {
      const { appendFileSync } = await import('node:fs');
      appendFileSync(process.env.GITHUB_STEP_SUMMARY, `${summary}\n`);
    }
    process.exitCode = 0;
  });
}
