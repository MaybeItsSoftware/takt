// Notes read as Markdown. The text is parsed to a tree and the tree drawn as
// elements, so nothing in a note is ever HTML here: a tag is shown as typed.

import type { Nodes } from 'mdast';
import { fromMarkdown } from 'mdast-util-from-markdown';
import { gfmFromMarkdown } from 'mdast-util-gfm';
import { gfm } from 'micromark-extension-gfm';
import type { ComponentChildren } from 'preact';
import { useMemo } from 'preact/hooks';
import { safeLink } from '../links';

export default function Markdown(props: { text: string }) {
  const tree = useMemo(
    () =>
      fromMarkdown(props.text, {
        extensions: [gfm()],
        mdastExtensions: [gfmFromMarkdown()],
      }),
    [props.text],
  );
  return <div class="markdown">{draw(tree)}</div>;
}

/** A line break in a note is one when read, as Obsidian draws it. */
function lines(text: string): ComponentChildren {
  return text.split('\n').flatMap((line, at) => (at ? [<br key={at} />, line] : [line]));
}

function draw(node: Nodes, key?: number): ComponentChildren {
  const inside = () =>
    'children' in node ? (node.children as Nodes[]).map((child, at) => draw(child, at)) : null;
  switch (node.type) {
    case 'root':
      return inside();
    case 'paragraph':
      return <p key={key}>{inside()}</p>;
    case 'heading': {
      // The dialog's own title is the h2 above these.
      const Tag = `h${Math.min(node.depth + 2, 6)}` as 'h3';
      return (
        <Tag key={key} class={`level-${node.depth}`}>
          {inside()}
        </Tag>
      );
    }
    case 'text':
      return lines(node.value);
    case 'html':
      return <span key={key}>{node.value}</span>;
    case 'emphasis':
      return <em key={key}>{inside()}</em>;
    case 'strong':
      return <strong key={key}>{inside()}</strong>;
    case 'delete':
      return <del key={key}>{inside()}</del>;
    case 'inlineCode':
      return <code key={key}>{node.value}</code>;
    case 'code':
      return (
        <pre key={key}>
          <code>{node.value}</code>
        </pre>
      );
    case 'blockquote':
      return <blockquote key={key}>{inside()}</blockquote>;
    case 'break':
      return <br key={key} />;
    case 'thematicBreak':
      return <hr key={key} />;
    case 'list':
      return node.ordered ? (
        <ol key={key} start={node.start ?? 1}>
          {inside()}
        </ol>
      ) : (
        <ul key={key}>{inside()}</ul>
      );
    case 'listItem':
      return typeof node.checked === 'boolean' ? (
        <li key={key} class="checked-item">
          <input type="checkbox" checked={node.checked} disabled aria-label="Done" />
          <div>{inside()}</div>
        </li>
      ) : (
        <li key={key}>{inside()}</li>
      );
    case 'link':
      return link(node.url, inside(), key);
    // Loading a picture would tell its server the note was read.
    case 'image':
      return link(node.url, node.alt || 'Picture', key);
    case 'table': {
      const [head, ...rows] = node.children;
      return (
        <div key={key} class="table">
          <table>
            <thead>
              <tr>
                {head?.children.map((cell, at) => (
                  <th key={at}>{cell.children.map((child, each) => draw(child, each))}</th>
                ))}
              </tr>
            </thead>
            <tbody>
              {rows.map((row, at) => (
                <tr key={at}>
                  {row.children.map((cell, each) => (
                    <td key={each}>{cell.children.map((child, one) => draw(child, one))}</td>
                  ))}
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      );
    }
    default:
      return 'children' in node ? <span key={key}>{inside()}</span> : null;
  }
}

function link(url: string, children: ComponentChildren, key?: number): ComponentChildren {
  const href = safeLink(url);
  if (!href) return <span key={key}>{children}</span>;
  return (
    <a key={key} href={href} target="_blank" rel="noopener noreferrer">
      {children}
    </a>
  );
}
