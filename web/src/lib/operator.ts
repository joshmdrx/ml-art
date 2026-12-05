/**
 * T-093 — who artists and sellers contract with (the operator's name and
 * geographic address), shown under each acceptance checkbox.
 *
 * Server-side only: read from `OPERATOR_DETAILS`, which the web deploy
 * syncs from SSM (`/ml-art-prod/operator_details`, the same value the API
 * records with each acceptance). Kept out of the repo and the client JS
 * so the address isn't public (decisions.md 2026-12-05). Call it from a
 * server component and pass the result down as a prop.
 */
export function operatorDetails(): string | null {
  const v = process.env.OPERATOR_DETAILS?.trim();
  return v ? v : null;
}
