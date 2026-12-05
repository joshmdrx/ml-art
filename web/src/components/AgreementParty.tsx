import { OPERATOR } from "@/lib/policies";

/**
 * T-093 — names the other party under an acceptance checkbox (publish,
 * claim, payout setup). The operator's name and address live here and in
 * the recorded acceptance rather than on the public policy pages.
 */
export function AgreementParty() {
  return (
    <p className="mt-1 pl-6 text-xs text-muted">
      Your agreement is with {OPERATOR.name}, {OPERATOR.address}.
    </p>
  );
}
