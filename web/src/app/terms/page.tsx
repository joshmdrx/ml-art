import Link from "next/link";
import type { Metadata } from "next";
import { PolicyPage } from "@/components/PolicyPage";
import { TERMS_VERSION } from "@/lib/policies";

export const metadata: Metadata = {
  title: "Terms",
  description: "The rules of using Wander, in plain English.",
};

/**
 * `/terms` — Terms of use (T-093 rewrite; was the short 2026 version).
 *
 * Versioned: `TERMS_VERSION` in `lib/policies.ts` must match
 * `core::policies::TERMS_VERSION`. Artists accept a specific version
 * when they publish a page or claim a preview (recorded in
 * `policy_acceptances`). Material changes: email users first (§ Changes).
 *
 * Plain-English drafting, not lawyer-reviewed yet — see decisions.md
 * 2026-11-27 and TODO T-093. Operator name/address are shown at
 * acceptance (`AgreementParty`), not here — decisions.md 2026-12-05.
 */
export default function TermsPage() {
  return (
    <PolicyPage
      title="Terms"
      summary="The short version: you keep your work, you only upload what's yours, behave decently, and we can take things down when they break these rules."
      version={TERMS_VERSION}
    >
      <h2>Who we are</h2>
      <p>
        Wander (wander.gallery) is a place to discover independent artists and
        galleries, mostly in the UK. It&apos;s run by an independent sole
        trader based in England, and these terms are an agreement between you
        and us. Artists and sellers see the operator&apos;s full name and
        address when they accept these terms. You can reach us any time at{" "}
        <a href="mailto:info@wander.gallery">info@wander.gallery</a>.
      </p>
      <p>
        By using Wander you agree to these terms, our{" "}
        <Link href="/content-policy">content policy</Link> and, if you sell
        through Wander, the <Link href="/seller-terms">seller agreement</Link>.
        Our <Link href="/privacy">privacy notice</Link> explains what we do
        with your data.
      </p>

      <h2>Accounts</h2>
      <p>
        Anyone can browse. You need an account to save, follow, list work or
        buy, and you must be 18 or over to list or sell work. Keep your sign-in
        details to yourself; you&apos;re responsible for what happens on your
        account. An account belongs to one person. A gallery or studio page
        should be run by someone authorised to act for that gallery or studio.
      </p>

      <h2>Your work stays yours</h2>
      <p>
        Anything you upload (images, descriptions, prices, studio details) is
        yours. We don&apos;t claim ownership. Listing is free, and we don&apos;t
        take a cut of enquiries or of any sale you arrange yourself.
      </p>
      <p>
        You give us a non-exclusive, royalty-free permission to host, copy,
        resize, crop and display what you upload so Wander can work: on the
        site, in search results, in emails to people who follow you, and in
        the preview cards that appear when someone shares a link. You also let
        us feature your work, credited to you, when we promote Wander, for
        example on social media or in a newsletter.
      </p>
      <p>
        That permission ends when you delete the work or your account, except
        for copies we can&apos;t practically recall (link previews already
        shared, backups that roll off within 35 days) and records we need to
        keep for orders, disputes or the law.
      </p>

      <h2>What you promise when you upload</h2>
      <ul>
        <li>
          You made the work, or you have the right to publish and sell it. If
          you&apos;re a gallery listing an artist&apos;s work, you have their
          permission.
        </li>
        <li>
          You are who you say you are. Don&apos;t pretend to be another
          artist, gallery or person, or suggest a connection that doesn&apos;t
          exist.
        </li>
        <li>
          Your listings are accurate: title, medium, size, edition, condition
          and price.
        </li>
        <li>
          If AI generated or substantially shaped a work, you tick{" "}
          <strong>Made with AI</strong>{" "}so it&apos;s labelled. AI work is
          welcome; undisclosed AI work isn&apos;t.
        </li>
        <li>
          What you upload follows the{" "}
          <Link href="/content-policy">content policy</Link> and the law.
        </li>
      </ul>

      <h2>Be decent</h2>
      <p>
        Don&apos;t use Wander to harass anyone, send spam, send unsolicited
        commercial messages through the enquiry system, or upload anything
        illegal.
      </p>
      <p>
        Don&apos;t scrape the platform at scale, get around rate limits, or
        otherwise interfere with how it works. Wander is free for people to
        enjoy; bulk copying isn&apos;t.
      </p>

      <h2>Reporting problems</h2>
      <p>
        Every artist page and artwork has a <strong>Report</strong>{" "}link. Use
        it for copyright problems, impersonation, work that isn&apos;t the
        artist&apos;s, unlabelled AI work, or anything illegal or abusive. You
        can also email{" "}
        <a href="mailto:info@wander.gallery">info@wander.gallery</a>. The{" "}
        <Link href="/content-policy">content policy</Link> explains what happens
        next and how to complain about a decision.
      </p>

      <h2>When we remove things</h2>
      <p>
        We can remove or hide any content, pause any page, and suspend or
        close any account, at any time, if we reasonably believe it breaks
        these terms, the content policy or the law, puts other people at risk,
        or exposes Wander to legal liability. We can also decline to list work
        or approve an artist page.
      </p>
      <p>
        We&apos;ll usually tell you what we did and why, and give you a chance
        to respond, unless the law stops us or telling you would put someone
        at risk. If we suspend an account that sells through Wander, we may
        hold payouts while we look into it, as the{" "}
        <Link href="/seller-terms">seller agreement</Link> explains.
      </p>

      <h2>Moderation</h2>
      <p>
        We automatically screen uploaded images for things like explicit
        content and visible illegal material. If something is flagged by
        mistake, <a href="mailto:info@wander.gallery">email us</a> and a person
        will review it.
      </p>

      <h2>Buying</h2>
      <p>
        When you buy through Wander&apos;s checkout, you&apos;re buying from
        the artist or gallery, not from Wander. Wander runs the platform and
        collects payment for them through Stripe. Your rights to cancel or
        return depend on whether the seller is selling as a business. The{" "}
        <Link href="/seller-terms">seller agreement</Link> sets out what every
        seller must do, and we&apos;ll help if something goes wrong: email{" "}
        <a href="mailto:info@wander.gallery">info@wander.gallery</a>.
      </p>
      <p>
        If you arrange a sale with an artist yourself after an enquiry,
        that&apos;s between you and them. We aren&apos;t part of it.
      </p>

      <h2>Selling</h2>
      <p>
        Selling through Wander&apos;s checkout is optional. If you do, the{" "}
        <Link href="/seller-terms">seller agreement</Link> applies too,
        including Wander&apos;s 15% commission on each order paid through it.
        Payments and payouts are handled by Stripe.
      </p>

      <h2>No warranty</h2>
      <p>
        Wander is provided as it is. The site might be slow or unavailable,
        and search results might be odd. We&apos;ll do our best to keep things
        working, but we don&apos;t promise uptime or perfect results. We
        don&apos;t check every listing, and we aren&apos;t responsible for what
        users upload or for sales between buyers and sellers.
      </p>

      <h2>Liability</h2>
      <p>
        Nothing in these terms limits liability that can&apos;t legally be
        limited, such as for death or personal injury caused by negligence,
        for fraud, or your statutory rights as a consumer.
      </p>
      <p>
        Otherwise, we aren&apos;t liable for indirect or unforeseeable losses,
        or for lost profits, business or data. Our total liability to you
        under these terms is limited to the greater of £100 or the fees you
        paid Wander in the 12 months before the claim.
      </p>
      <p>
        If you use Wander for a business (as most galleries and selling
        artists do) and something you upload or sell leads to a claim against
        us, such as a copyright claim, you&apos;ll cover our reasonable costs
        of dealing with it.
      </p>

      <h2>Leaving</h2>
      <p>
        You can stop using Wander and delete your work at any time. To close
        your account, email{" "}
        <a href="mailto:info@wander.gallery">info@wander.gallery</a>. Orders
        already placed still need to be fulfilled or refunded.
      </p>

      <h2>Disputes</h2>
      <p>
        English law applies. If you&apos;re a consumer living in Scotland or
        Northern Ireland, you can also bring a claim in your local courts.
        Otherwise, the courts of England and Wales have jurisdiction. Please
        email us first; most things can be sorted out quickly.
      </p>

      <h2>Changes</h2>
      <p>
        If we change anything material in these terms, signed-up users will
        get an email before it takes effect, and artists will be asked to
        accept the new version. This page is the source of truth for
        what&apos;s currently in force.
      </p>
    </PolicyPage>
  );
}
