import Link from "next/link";
import type { Metadata } from "next";
import { PolicyPage } from "@/components/PolicyPage";
import { SELLER_TERMS_VERSION } from "@/lib/policies";

export const metadata: Metadata = {
  title: "Seller agreement",
  description: "What artists and galleries agree to when they sell through Wander's checkout.",
};

/**
 * `/seller-terms` — Seller agreement (T-093). Accepted by ticking the box
 * next to "Set up payouts" (`EnableSalesButton`); the API records
 * `SELLER_TERMS_VERSION` in `policy_acceptances` before Stripe Connect
 * onboarding. Keep the version in step with `core::policies`.
 *
 * Commission (15%) and UK-only shipping match the marketplace build
 * (M-01..M-11, T-090). Not lawyer-reviewed yet — see TODO T-093.
 */
export default function SellerTermsPage() {
  return (
    <PolicyPage
      title="Seller agreement"
      summary="If you sell through Wander's checkout: describe work honestly, ship it well, and look after your buyers. Wander takes 15% and Stripe pays you the rest."
      version={SELLER_TERMS_VERSION}
    >
      <p>
        This agreement applies on top of the <Link href="/terms">terms</Link>{" "}
        and <Link href="/content-policy">content policy</Link> when you turn on
        direct sales (&quot;Set up payouts&quot; in your studio). Listing and
        enquiries stay free; you never have to sell through Wander.
      </p>

      <h2>Who can sell</h2>
      <ul>
        <li>You&apos;re 18 or over and based in the UK.</li>
        <li>
          You complete Stripe&apos;s identity checks truthfully. Payments are
          processed by Stripe, and by selling you also agree to the{" "}
          <a href="https://stripe.com/connect-account/legal" target="_blank" rel="noopener noreferrer">
            Stripe Connected Account Agreement
          </a>
          .
        </li>
        <li>
          You have the right to sell every work you list. A gallery selling an
          artist&apos;s work has their agreement to do so.
        </li>
      </ul>

      <h2>Listing</h2>
      <ul>
        <li>
          Describe each work accurately: title, medium, dimensions, edition
          size and how many are left, condition, and whether it&apos;s framed.
        </li>
        <li>Photos show the actual work, without misleading edits.</li>
        <li>Label work made with AI (the &quot;Made with AI&quot; box).</li>
        <li>
          Keep availability up to date. If you sell a work elsewhere, mark it
          sold, or for editions record the copies sold elsewhere, so nobody
          pays for something you can&apos;t send.
        </li>
        <li>The price you set includes any VAT you have to charge.</li>
      </ul>

      <h2>The sale</h2>
      <p>
        Each sale is a contract between you and the buyer. Wander provides the
        platform and, through Stripe, collects payment on your behalf as your
        limited payment-collection agent. Once a buyer has paid through
        checkout, they&apos;ve paid you, even before your payout arrives.
      </p>

      <h2>Fees and payouts</h2>
      <ul>
        <li>
          Wander takes a <strong>15% commission</strong>{" "}on the price of each
          order paid through checkout.
        </li>
        <li>
          Stripe&apos;s card processing fees are deducted before your payout.
        </li>
        <li>
          Stripe pays the rest to your bank on its usual schedule. Your studio
          shows each order&apos;s payout.
        </li>
        <li>
          Taxes on your income, and VAT if you&apos;re registered, are your
          responsibility.
        </li>
        <li>
          UK law requires platforms like Wander to collect some seller details
          (such as name, address and tax reference) and report sellers&apos;
          earnings to HMRC once they pass certain thresholds. If that applies
          to you, we&apos;ll ask for the details and share them with HMRC.
        </li>
      </ul>

      <h2>Shipping</h2>
      <ul>
        <li>Wander&apos;s checkout currently sells to UK addresses only.</li>
        <li>
          Dispatch within 7 days of the order unless the listing says
          otherwise, and add tracking in your studio when you ship.
        </li>
        <li>
          Pack work so it arrives safely, and use a tracked service that
          covers its value. The work is your responsibility until it&apos;s
          delivered, so loss or damage in transit is yours to sort out with
          the buyer and your carrier.
        </li>
      </ul>

      <h2>Cancellations, returns and refunds</h2>
      <p>
        If you sell as a business (regularly, to make money), UK consumer law
        gives buyers 14 days after delivery to cancel for any reason. You must
        then refund them, including standard delivery, within 14 days of
        getting the work back. Commissioned or personalised work made to the
        buyer&apos;s specification is exempt.
      </p>
      <p>Whether or not you sell as a business, every buyer gets a refund if:</p>
      <ul>
        <li>the work doesn&apos;t arrive;</li>
        <li>it arrives damaged; or</li>
        <li>it&apos;s significantly different from the listing.</li>
      </ul>
      <p>
        We may issue a refund through checkout when one of these applies, or
        when you can&apos;t fulfil an order. The refund comes out of that
        order&apos;s payout, or from future payouts if it has already been
        paid.
      </p>

      <h2>Disputes and chargebacks</h2>
      <p>
        If a buyer disputes a payment with their bank, we&apos;ll ask you for
        evidence (tracking, photos, messages) and respond for you through
        Stripe. If the dispute is lost, the amount and Stripe&apos;s dispute
        fee come out of your payouts, unless the dispute was our fault.
      </p>

      <h2>When we can hold payouts or stop sales</h2>
      <p>
        We can turn off direct sales, hold payouts, or recover amounts already
        paid out, if we reasonably suspect fraud, if there&apos;s an open
        dispute or copyright complaint about the work, or if you break this
        agreement, the terms or the content policy. We&apos;ll tell you why
        unless the law prevents it.
      </p>

      <h2>Stopping</h2>
      <p>
        You can turn off direct sales at any time by emailing{" "}
        <a href="mailto:info@wander.gallery">info@wander.gallery</a>. Orders
        already paid still need to be shipped or refunded.
      </p>

      <h2>Changes</h2>
      <p>
        We&apos;ll email you before any material change to this agreement
        takes effect, and ask you to accept the new version before your next
        payout setup.
      </p>
    </PolicyPage>
  );
}
