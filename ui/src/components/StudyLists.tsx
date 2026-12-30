// Pieces of Study lists used on several screens: naming one, adding a Source, going to the next entry.
import { useEffect, useState, type ReactNode } from "react";
import { api, errorText } from "../api";
import type { Importer } from "../App";
import { Icon } from "../Icons";
import { watchLink } from "../lib";
import type { LibraryItem, ListEntry, Next, StudyList } from "../types";
import { Dialog, href, useToast } from "../ui";

const Wrong = ({ children }: { children: string }) => (
  <p className="field-err" role="alert">
    <Icon name="warn" />
    <span>{children}</span>
  </p>
);

/** `onName` may refuse the name by throwing. */
export function NameList({ title, name = "", yes, onName, onClose }: { title: string; name?: string; yes: string; onName: (name: string) => Promise<void>; onClose: () => void }) {
  const [text, setText] = useState(name);
  const [error, setError] = useState<string | null>(null);
  return (
    <Dialog title={title} onClose={onClose}>
      <form
        className="stack"
        onSubmit={(e) => {
          e.preventDefault();
          onName(text).then(onClose, (e) => setError(errorText(e)));
        }}
      >
        <label className="stack-label">
          Tên danh sách
          <input className="field" data-autofocus value={text} onChange={(e) => setText(e.target.value)} />
        </label>
        {error && <Wrong>{error}</Wrong>}
        <div className="dlg-actions">
          <button className="btn btn-quiet" type="button" onClick={onClose}>
            Huỷ
          </button>
          <button className="btn btn-primary" type="submit" disabled={!text.trim()}>
            {yes}
          </button>
        </div>
      </form>
    </Dialog>
  );
}

/** Puts a Source in a Study list, or in a new one. */
export function AddToList({ item, onClose }: { item: LibraryItem; onClose: () => void }) {
  const toast = useToast();
  const [lists, setLists] = useState<StudyList[] | null>(null);
  const [name, setName] = useState("");
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    api.studyLists(item.id).then(setLists, (e) => setError(errorText(e)));
  }, [item.id]);
  const add = async (list: () => Promise<number>, called: string) => {
    try {
      const added = await api.addToStudyList(await list(), item.id);
      toast(added ? `Đã thêm vào ${called}` : `Bài này đã có trong ${called}`);
      onClose();
    } catch (e) {
      setError(errorText(e));
    }
  };
  return (
    <Dialog title="Thêm vào danh sách học" onClose={onClose}>
      <p className="muted" lang="ja">
        {item.title}
      </p>
      {lists && lists.length > 0 && (
        <ul className="pick-list">
          {lists.map((l) => (
            <li key={l.id}>
              <button type="button" disabled={l.has} onClick={() => add(async () => l.id, l.name)}>
                <b>{l.name}</b>
                <span className="muted small">{l.has ? "Đã có bài này" : `${l.total} bài`}</span>
              </button>
            </li>
          ))}
        </ul>
      )}
      <form
        className="stack"
        onSubmit={(e) => {
          e.preventDefault();
          void add(() => api.addStudyList(name), name.trim());
        }}
      >
        <label className="stack-label">
          Danh sách mới
          <input className="field" value={name} onChange={(e) => setName(e.target.value)} />
        </label>
        {error && <Wrong>{error}</Wrong>}
        <div className="dlg-actions">
          <button className="btn btn-quiet" type="button" onClick={onClose}>
            Đóng
          </button>
          <button className="btn btn-primary" type="submit" disabled={!name.trim()}>
            Tạo và thêm
          </button>
        </div>
      </form>
    </Dialog>
  );
}

/** Opens an entry and stays in its Study list. A Playlist video is prepared only now. */
export function OpenEntry({ entry, list, importer, className, label, children }: { entry: ListEntry; list: number; importer: Importer; className: string; label?: string; children: ReactNode }) {
  return entry.source ? (
    <a className={className} href={href({ name: "study", id: entry.source.id, list })} aria-label={label}>
      {children}
    </a>
  ) : (
    <button className={className} type="button" aria-label={label} disabled={!!importer.busy} onClick={() => importer.openYoutube(watchLink(entry.videoId!), list)}>
      {children}
    </button>
  );
}

/** Shown at the last Line of a Source opened from a Study list. Nothing moves on by itself. */
export function NextInList({ list, sourceId, importer }: { list: number; sourceId: number; importer: Importer }) {
  const [next, setNext] = useState<Next | null>(null);
  useEffect(() => {
    let here = true;
    api.nextInList(list, sourceId).then((n) => here && setNext(n), () => {});
    return () => {
      here = false;
    };
  }, [list, sourceId]);
  if (!next) return null;
  return (
    <div className="next-entry" role="status">
      {next.entry ? (
        <>
          <span className="next-what">
            <span className="muted small">Câu cuối rồi. Bài kế trong {next.list}</span>
            <b lang="ja">{next.entry.title}</b>
          </span>
          <OpenEntry entry={next.entry} list={list} importer={importer} className="btn btn-primary">
            Bài tiếp theo <Icon name="arrow" />
          </OpenEntry>
        </>
      ) : (
        <>
          <span className="next-what">
            <b>Bạn đã học hết danh sách {next.list}</b>
          </span>
          <a className="btn btn-quiet" href={href({ name: "lists", id: list })}>
            Xem danh sách
          </a>
        </>
      )}
    </div>
  );
}
