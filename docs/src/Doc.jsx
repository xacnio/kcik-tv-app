import React from 'react';
import ReactMarkdown from 'react-markdown';
import remarkGfm from 'remark-gfm';
import { ArrowLeft } from '@phosphor-icons/react';

// Heading ids as GitHub makes them, so a document's own #links work here too.
const text = (c) => (Array.isArray(c) ? c.map(text).join('') : typeof c === 'string' ? c : c?.props ? text(c.props.children) : '');
const slug = (c) => text(c).trim().toLowerCase().replace(/[^\w\- ]/g, '').replace(/ /g, '-');

const jump = (e, href) => {
  const el = document.getElementById(decodeURIComponent(href.slice(1)));
  if (!el) return;
  e.preventDefault();
  el.scrollIntoView({ behavior: 'smooth', block: 'start' });
  history.replaceState(null, '', href);
};

const md = {
  h1: ({ node, ...p }) => <h1 {...p} className="font-display text-3xl font-normal sm:text-4xl" />,
  h2: ({ node, ...p }) => <h2 {...p} id={slug(p.children)} className="mt-12 scroll-mt-24 text-xl font-semibold tracking-tight" />,
  h3: ({ node, ...p }) => <h3 {...p} id={slug(p.children)} className="mt-8 scroll-mt-24 text-base font-semibold" />,
  h4: ({ node, ...p }) => <h4 {...p} className="mt-6 text-sm font-semibold" />,
  p: ({ node, ...p }) => <p {...p} className="mt-4 text-[15px] leading-relaxed text-soft" />,
  ul: ({ node, ...p }) => <ul {...p} className="mt-4 list-disc space-y-2 pl-5 text-[15px] leading-relaxed text-soft marker:text-muted" />,
  ol: ({ node, ...p }) => <ol {...p} className="mt-4 list-decimal space-y-2 pl-5 text-[15px] leading-relaxed text-soft marker:text-muted" />,
  li: ({ node, ...p }) => <li {...p} className="pl-1" />,
  a: ({ node, href = '', ...p }) =>
    href.startsWith('#') ? (
      <a {...p} href={href} className="link" onClick={(e) => jump(e, href)} />
    ) : /^[a-z]+:/i.test(href) ? (
      <a {...p} href={href} className="link" target="_blank" rel="noreferrer" />
    ) : (
      // The other documents of this site (relative links).
      <a {...p} href={href} className="link" />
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

/** A Markdown document (the privacy policy, the terms), built into its page. */
export default function Doc({ markdown, sourceUrl }) {
  return (
    <main className="mx-auto max-w-3xl px-5 pb-24 pt-10 sm:px-6 sm:pt-14">
      <a href={import.meta.env.BASE_URL} className="inline-flex items-center gap-2 text-sm text-muted transition-colors hover:text-white">
        <ArrowLeft size={16} /> Back to the site
      </a>

      <article className="mt-8">
        <ReactMarkdown remarkPlugins={[remarkGfm]} components={md}>{markdown}</ReactMarkdown>
      </article>

      <p className="mt-12 text-[13px] text-muted">
        Also on{' '}
        <a className="link" href={sourceUrl} target="_blank" rel="noreferrer">GitHub</a>, with its full history.
      </p>
    </main>
  );
}
