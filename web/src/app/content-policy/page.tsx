import Link from "next/link";
import type { Metadata } from "next";
import { PolicyPage } from "@/components/PolicyPage";
import { CONTENT_POLICY_VERSION } from "@/lib/policies";

export const metadata: Metadata = {
  title: "Content policy",
  description:
    "What can go on Wander, how to report a problem or a copyright issue, and what we do about it.",
};

/**
 * `/content-policy` — what's allowed, reporting, copyright notice and
 * counter-notice, repeat infringers, AI labelling, appeals, draft pages
 * (T-093). The Report link (`ReportButton`) and the `/admin/reports`
 * queue implement the reporting and complaints parts. This doubles as
 * the Online Safety Act terms-of-service disclosure for how we handle
 * illegal content and complaints.
 *
 * Commitments here (review times, 60-day draft expiry) are promises:
 * change them only with the code (`core::drafts`,
 * `admin::drafts::PREVIEW_LINK_DAYS`). Not lawyer-reviewed yet.
 */
export default function ContentPolicyPage() {
  return (
    <PolicyPage
      title="Content policy"
      summary="Original work, honestly labelled, from the people who made it. Here's what isn't allowed, how to report it, and what we do."
      version={CONTENT_POLICY_VERSION}
    >
      <h2>What belongs on Wander</h2>
      <p>
        Art made by the artist whose page it&apos;s on, or listed by a gallery
        or studio with the artist&apos;s agreement: painting, drawing, print,
        photography, sculpture, textiles, digital work and more.
      </p>

      <h2>Not allowed</h2>
      <ul>
        <li>
          <strong>Other people&apos;s work.</strong>{" "}Anything you didn&apos;t
          make and don&apos;t have the right to publish or sell, including
          copies, unauthorised reproductions and forgeries.
        </li>
        <li>
          <strong>Impersonation.</strong>{" "}Pretending to be another artist,
          gallery or person, or implying an endorsement or connection that
          doesn&apos;t exist.
        </li>
        <li>
          <strong>Illegal content.</strong>{" "}Including anything sexualising
          children, terrorist content, threats, and content that incites
          violence or hatred. We report illegal content to the authorities
          where the law requires it or it&apos;s right to.
        </li>
        <li>
          <strong>Sexually explicit content.</strong>{" "}See &quot;Nudity in
          art&quot; below.
        </li>
        <li>
          <strong>Harassment and hate.</strong>{" "}Content that targets people
          for who they are, or messages sent to intimidate or abuse.
        </li>
        <li>
          <strong>Misleading listings and scams.</strong>{" "}False descriptions,
          fake availability, attempts to take payment outside a sale you
          intend to honour.
        </li>
        <li>
          <strong>Other people&apos;s personal information</strong>{" "}without
          their consent.
        </li>
      </ul>

      <h2>Nudity in art</h2>
      <p>
        Nudity is part of art, and it&apos;s welcome here: life drawing,
        figurative painting and sculpture, and photography with an artistic
        purpose. What isn&apos;t allowed is sexually explicit or pornographic
        content, or any sexual or nude depiction of anyone who is, or appears
        to be, under 18. Images are screened automatically, and a person
        reviews anything flagged by mistake.
      </p>

      <h2 id="ai">AI-generated work</h2>
      <p>
        AI-generated and AI-assisted work is allowed, but it must be labelled.
        If AI generated a work or substantially shaped how it looks, tick{" "}
        <strong>Made with AI</strong>{" "}when you edit it, and the artwork page
        will say so. Small edits like colour correction or removing dust
        don&apos;t need a label.
      </p>
      <p>
        Unlabelled AI work can be reported, and we may label or remove it.
        Using AI to imitate a specific artist and present the result as theirs
        counts as impersonation.
      </p>

      <h2>How to report something</h2>
      <p>
        Use the <strong>Report</strong>{" "}link on any artist page or artwork, or
        email <a href="mailto:info@wander.gallery">info@wander.gallery</a>. You
        don&apos;t need an account. Copyright, impersonation and
        not-the-artist&apos;s-work reports need your name, an email we can
        reach you at and a short good-faith statement, because we may act on
        them and pass them on to the person who uploaded the work.
      </p>
      <p>
        We aim to review every report within 2 working days, and reports of
        illegal content and copyright notices as quickly as we can. If you
        gave an email, we&apos;ll tell you what we decided.
      </p>

      <h2>Copyright notices</h2>
      <p>If you think work on Wander infringes your copyright, tell us:</p>
      <ul>
        <li>which page or artwork it is (the Report link fills this in);</li>
        <li>
          what your original work is and where it was first published, if
          anywhere;
        </li>
        <li>your name and contact details; and</li>
        <li>
          that you believe in good faith the use isn&apos;t authorised, and
          that you own the rights or are authorised to act for whoever does.
        </li>
      </ul>
      <p>
        When we get a notice that looks valid, we remove or hide the work
        promptly and tell the person who uploaded it, including who
        complained (so they can sort it out directly) and how to respond.
      </p>

      <h2>If your work was removed</h2>
      <p>
        If you think we got it wrong, for example you made the work or have a
        licence, reply to our email or write to{" "}
        <a href="mailto:info@wander.gallery">info@wander.gallery</a> with the
        subject &quot;Appeal&quot; and tell us why. We&apos;ll take a fresh
        look and reply within 14 days. For a copyright removal, we may share
        your response with the person who complained, and restore the work if
        they don&apos;t take it further.
      </p>

      <h2>What we can do</h2>
      <p>
        Depending on how serious it is and whether it&apos;s happened before,
        we may:
      </p>
      <ul>
        <li>add a label or ask you to fix a listing;</li>
        <li>remove an artwork (you can&apos;t republish it unless we restore it);</li>
        <li>pause an artist page;</li>
        <li>
          suspend or close an account, and hold payouts as the{" "}
          <Link href="/seller-terms">seller agreement</Link> explains; and
        </li>
        <li>report illegal content to the authorities.</li>
      </ul>
      <p>
        <strong>Repeat infringers:</strong>{" "}accounts that repeatedly upload
        work they don&apos;t have the rights to will be closed.
      </p>

      <h2>Complaints</h2>
      <p>
        You can complain about any decision we make, or about how we handle
        reports, by emailing{" "}
        <a href="mailto:info@wander.gallery">info@wander.gallery</a> with the
        subject &quot;Complaint&quot;. We&apos;ll acknowledge it within 2
        working days and reply in full within 14 days.
      </p>

      <h2>Example pages for galleries and studios</h2>
      <p>
        Sometimes we build a private example page to show a gallery or studio
        what Wander would look like for them, using only what&apos;s on their
        own public website, with credits. These pages are never public: they
        can only be seen through a private link sent to the organisation, and
        search engines are told not to index them.
      </p>
      <p>
        The organisation can claim the page, or delete it instantly with the
        &quot;Remove it&quot; button. An unclaimed example page is deleted
        automatically when its link expires, 60 days after it was shared. To
        ask us to remove one, email{" "}
        <a href="mailto:info@wander.gallery">info@wander.gallery</a>.
      </p>

      <h2>Children</h2>
      <p>
        Wander isn&apos;t aimed at children. You must be 18 or over to list or
        sell work.
      </p>
    </PolicyPage>
  );
}
