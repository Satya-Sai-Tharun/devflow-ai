const REASONS: Record<string, string> = {
  completed_verified: "Checks passed",
  completed_partial: "Partly completed",
  approval_rejected: "Approval was rejected",
  approval_expired: "Approval expired before anyone decided",
  verification_failed: "The agent's checks failed",
  retries_exhausted: "Stopped after repeated errors",
  budget_exhausted: "Ran out of time (30-minute limit)",
  policy_denied: "Stopped by a policy rule",
  internal_error: "Internal error. Report it with the request ID.",
  cancelled_by_request: "Cancelled",
};

export const reasonText = (reason: string | null) =>
  reason && Object.hasOwn(REASONS, reason) ? REASONS[reason] : "Reason unavailable";
