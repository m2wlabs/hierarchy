// Typed mapping from Hub error codes to UI copy. Match on `code`, never on
// the message text.

export type HubErrorCopy = {
  title: string;
  text: string;
  blocking: boolean;
  retryable: boolean;
  retryLabel: string;
};

export function isBlockingHubError(code: string): boolean {
  return (
    code === "db.wrong_key" ||
    code === "db.corrupt" ||
    code.startsWith("keychain.")
  );
}

/** Non-dismissable recovery instructions for fatal startup errors. */
export function blockingRecoveryText(code: string): string {
  if (code === "db.wrong_key") {
    return "The Hub database was encrypted with a different key. Restore the keychain entry for Hierarchy or restore the original database backup, then restart Hierarchy.";
  }
  if (code === "db.corrupt") {
    return "The Hub database failed its integrity check. Restore the latest database backup from the Hierarchy data folder, then restart Hierarchy.";
  }
  if (code === "keychain.unavailable") {
    return "The system keychain is not available. Unlock the keychain or start Hierarchy in a desktop session with keychain access, then restart.";
  }
  if (code === "keychain.corrupt") {
    return "The Hierarchy keychain entry is corrupt. Remove the Hierarchy entry in your system keychain and restore the matching database backup.";
  }
  if (code === "keychain.missing_key") {
    return "The keychain entry for Hierarchy is missing. Restore the keychain entry that matches your database, then restart Hierarchy.";
  }
  return "Hierarchy cannot open its local data. Check the keychain and database backup, then restart the app.";
}

export function hubErrorCopy(
  code: string,
  opts: { retryable?: boolean } = {},
): HubErrorCopy {
  const blocking = isBlockingHubError(code);
  const retryable = opts.retryable ?? false;
  if (code === "hook.blocked") {
    return {
      title: "Blocked by a hook",
      text: "A blocking hook rejected this action. Review the findings and fix the cause before retrying.",
      blocking,
      retryable: false,
      retryLabel: "Retry",
    };
  }
  if (code === "evidence.invalid") {
    return {
      title: "Evidence rejected",
      text: "The evidence did not pass validation. Review the findings and post corrected evidence.",
      blocking: false,
      retryable: false,
      retryLabel: "Retry",
    };
  }
  if (code === "review.lease_held") {
    return {
      title: "Review is claimed by another reviewer",
      text: "Another reviewer holds the review lease. Wait for it to be released or ask a human to reassign the review.",
      blocking: false,
      retryable: true,
      retryLabel: "Try again",
    };
  }
  if (code === "review.lease_not_held") {
    return {
      title: "Review lease not held",
      text: "Claim the review before submitting a decision.",
      blocking: false,
      retryable: false,
      retryLabel: "Retry",
    };
  }
  if (code === "merge_check_failed") {
    return {
      title: "Merge checks failed",
      text: "A merge check did not pass. Review the message, fix the problem, then retry the merge.",
      blocking: false,
      retryable: true,
      retryLabel: "Retry merge",
    };
  }
  if (code === "task.agent_excluded") {
    return {
      title: "Agent is excluded from this task",
      text: "The task excludes this agent. Ask a human to reassign it to another agent.",
      blocking: false,
      retryable: false,
      retryLabel: "Retry",
    };
  }
  if (code === "vault.corrupt") {
    return {
      title: "Evidence vault integrity failure",
      text: "An evidence artifact failed its checksum check. Do not trust this artifact; export or restore it from backup.",
      blocking: false,
      retryable: false,
      retryLabel: "Retry",
    };
  }
  if (blocking) {
    return {
      title: "Hierarchy cannot open local data",
      text: blockingRecoveryText(code),
      blocking: true,
      retryable: false,
      retryLabel: "Restart",
    };
  }
  if (code === "project.paused") {
    return {
      title: "Project is paused",
      text: "Resume the project to continue work.",
      blocking: false,
      retryable: false,
      retryLabel: "Retry",
    };
  }
  if (retryable) {
    return {
      title: "Temporary failure",
      text: "The Hub could not complete the request right now. Retry in a moment.",
      blocking: false,
      retryable: true,
      retryLabel: "Retry",
    };
  }
  return {
    title: "Request failed",
    text: "The Hub rejected this request. Check the details and try again.",
    blocking: false,
    retryable: false,
    retryLabel: "Retry",
  };
}
