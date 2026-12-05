/**
 * T-093 — names the other party under an acceptance checkbox (publish,
 * claim, payout setup). `operator` comes from `operatorDetails()` in the
 * server parent, so the details never ship in the client bundle.
 */
export function AgreementParty({ operator }: { operator: string | null }) {
  return (
    <p className="mt-1 pl-6 text-xs text-muted">
      {operator
        ? `Your agreement is with ${operator}.`
        : "Your agreement is with the operator of Wander."}
    </p>
  );
}
