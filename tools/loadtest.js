// k6 load test of task reads and submission. Run it against a throwaway stack
// only: it creates tasks. See docs/PERFORMANCE.md for the recorded command.
import http from 'k6/http';
import { check } from 'k6';

const BASE = __ENV.BASE_URL || 'http://backend:8000';
const MODE = __ENV.MODE; // "get", "list" or "submit"
const RUN = __ENV.RUN || String(Date.now());

export const options = {
  vus: Number(__ENV.VUS || 10),
  duration: __ENV.DURATION || '60s',
  summaryTrendStats: ['avg', 'p(50)', 'p(95)', 'p(99)', 'max'],
};

const headers = { Authorization: `Bearer ${__ENV.TOKEN}`, 'Content-Type': 'application/json' };

function submit(key) {
  return http.post(`${BASE}/api/v1/tasks`, JSON.stringify({ prompt: 'load test task' }), {
    headers: { ...headers, 'Idempotency-Key': key },
  });
}

export function setup() {
  const response = submit(`${RUN}-setup`);
  if (response.status !== 202) throw new Error(`setup submit: ${response.status} ${response.body}`);
  return { id: response.json('task_id') };
}

export default function (data) {
  if (MODE === 'submit') {
    check(submit(`${RUN}-${__VU}-${__ITER}`), { ok: (r) => r.status === 202 });
    return;
  }
  const path = MODE === 'get' ? `/api/v1/tasks/${data.id}` : '/api/v1/tasks';
  check(http.get(`${BASE}${path}`, { headers }), { ok: (r) => r.status === 200 });
}
