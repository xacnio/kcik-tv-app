import React, { useEffect, useState } from 'react';
import ReactMarkdown from 'react-markdown';
import remarkGfm from 'remark-gfm';
import { ArrowLeft } from '@phosphor-icons/react';

// Dev: Vite serves docs/privacy_policy.md from the project root.
// Production: the deploy workflow copies it to dist/privacy_policy.md.
const POLICY_PATH = 'privacy_policy.md';

// Heading ids as GitHub makes them, so the policy's own #links work here too.
const text = (c) => (Array.isArray(c) ? c.map(text).join('') : typeof c === 'string' ? c : c?.props ? text(c.props.children) : '');
const slug = (c) => text(c).trim().toLowerCase().replace(/[^\w\- ]/g, '').replace(/ /g, '-');

// In-page links scroll here; a hash change would leave the privacy view.
const jump = (e, href) => {
  const el = document.getElementById(decodeURIComponent(href.slice(1)));
  if (!el) return;
  e.preventDefault();
  el.scrollIntoView({ behavior: 'smooth', block: 'start' });
};

const md = {
  h1: ({ node, ...p }) => <h1 {...p} className="font-display text-3xl font-normal sm:text-4xl" />,
  h2: ({ node, ...p }) => <h2 {...p} id={slug(p.children)} className="mt-12 scroll-mt-20 text-xl font-semibold tracking-tight" />,
  h3: ({ node, ...p }) => <h3 {...p} id={slug(p.children)} className="mt-8 scroll-mt-20 text-base font-semibold" />,
  h4: ({ node, ...p }) => <h4 {...p} className="mt-6 text-sm font-semibold" />,
  p: ({ node, ...p }) => <p {...p} className="mt-4 text-[15px] leading-relaxed text-soft" />,
  ul: ({ node, ...p }) => <ul {...p} className="mt-4 list-disc space-y-2 pl-5 text-[15px] leading-relaxed text-soft marker:text-muted" />,
  ol: ({ node, ...p }) => <ol {...p} className="mt-4 list-decimal space-y-2 pl-5 text-[15px] leading-relaxed text-soft marker:text-muted" />,
  li: ({ node, ...p }) => <li {...p} className="pl-1" />,
  a: ({ node, href = '', ...p }) =>
    href.startsWith('#') ? (
      <a {...p} href={href} className="link" onClick={(e) => jump(e, href)} />
    ) : (
      <a {...p} href={href} className="link" target="_blank" rel="noreferrer" />
    ),
  strong: ({ node, ...p }) => <strong {...p} className="font-semibold text-white" />,
  hr: () => <hr className="my-10 border-line" />,
  blockquote: ({ node, ...p }) => <blockquote {...p} className="mt-4 border-l-2 border-line-hi pl-4 text-muted" />,
  code: ({ node, ...p }) => <code {...p} className="rounded bg-surface-hi px-1.5 py-0.5 font-mono text-[13px]" />,
  table: ({ node, ...p }) => (
    <div className="mt-5 overflow-x-auto rounded-xl border border-line">
      <table {...p} className="w-full border-collapse text-left text-sm" />
    </div>
  ),
  th: ({ node, ...p }) => <th {...p} className="border-b border-line bg-surface px-3 py-2 font-semibold" />,
  td: ({ node, ...p }) => <td {...p} className="border-b border-line px-3 py-2 align-top text-soft" />,
};

export default function Privacy({ assetPath, sourceUrl }) {
  const [text, setText] = useState(null);
  const [failed, setFailed] = useState(false);

  useEffect(() => {
    let live = true;
    fetch(assetPath(POLICY_PATH), { cache: 'no-cache' })
      .then((r) => {
        if (!r.ok) throw new Error(String(r.status));
        return r.text();
      })
      .then((t) => {
        // A missing file can come back as the SPA's index.html.
        if (/^\s*<!doctype html/i.test(t)) throw new Error('not markdown');
        if (live) setText(t);
      })
      .catch(() => live && setFailed(true));
    return () => {
      live = false;
    };
  }, [assetPath]);

  return (
    <main className="mx-auto max-w-3xl px-5 pb-24 pt-10 sm:px-6 sm:pt-14">
      <a href="#top" className="inline-flex items-center gap-2 text-sm text-muted transition-colors hover:text-white">
        <ArrowLeft size={16} /> Back to the site
      </a>

      <article className="mt-8">
        {text != null ? (
          <ReactMarkdown remarkPlugins={[remarkGfm]} components={md}>{text}</ReactMarkdown>
        ) : failed ? (
          <div className="panel p-6">
            <h1 className="text-2xl font-semibold">Privacy policy</h1>
            <p className="mt-3 text-[15px] text-soft">
              The policy could not be loaded here. Read it on{' '}
              <a className="link" href={sourceUrl} target="_blank" rel="noreferrer">GitHub</a>.
            </p>
          </div>
        ) : (
          <p className="text-sm text-muted">Loading the privacy policy…</p>
        )}
      </article>
    </main>
  );
}
