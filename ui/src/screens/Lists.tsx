// Study lists: all of them, as a part of the library, and one with its entries.
import { useCallback, useEffect, useRef, useState, type PointerEvent } from "react";
import { api, errorText } from "../api";
import type { Importer } from "../App";
import { Cover, VideoCover } from "../components/Cover";
import { Empty, Failed, Loading } from "../components/State";
import { NameList, OpenEntry } from "../components/StudyLists";
import { Icon } from "../Icons";
import { fmtTime } from "../lib";
import { KIND } from "../library";
import type { ListEntry, ListView, StudyList } from "../types";
import { Confirm, go, href, useToast } from "../ui";

function Meter({ finished, total }: { finished: number; total: number }) {
  const pct = total ? Math.round((finished / total) * 100) : 0;
  return (
    <span className="meter" role="progressbar" aria-label="Đã xong" aria-valuenow={pct} aria-valuemin={0} aria-valuemax={100}>
      <span style={{ width: `${pct}%` }} />
    </span>
  );
}

export function Lists() {
  const [lists, setLists] = useState<StudyList[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [naming, setNaming] = useState(false);
  const load = useCallback(() => {
    setError(null);
    api.studyLists().then(setLists, (e) => setError(errorText(e)));
  }, []);
  useEffect(load, [load]);
  const make = (
    <button className="btn btn-quiet" type="button" onClick={() => setNaming(true)}>
      <Icon name="plus" />
      Danh sách mới
    </button>
  );
  return (
    <section>
      {error ? (
        <Failed error={error} next={<button className="btn btn-quiet" type="button" onClick={load}>Thử lại</button>} />
      ) : !lists ? (
        <Loading>Đang mở danh sách học</Loading>
      ) : lists.length === 0 ? (
        <Empty icon="shelf" title="Chưa có danh sách học nào" action={make}>
          Xếp các bài theo thứ tự để học lần lượt. Dán link một playlist YouTube ở trên cũng tạo ra một danh sách.
        </Empty>
      ) : (
        <>
          <div className="filters">{make}</div>
          <ul className="sources" aria-label="Danh sách học">
            {lists.map((l) => (
              <li className="source" key={l.id}>
                <a className="list-link" href={href({ name: "lists", id: l.id })}>
                  <span className="source-name">
                    <b>{l.name}</b>
                    <span className="muted small">{l.playlist ? "Từ playlist YouTube" : `${l.total} bài`}</span>
                  </span>
                  <span className="source-progress">
                    <span className="num">
                      Xong {l.finished} / {l.total}
                    </span>
                    <Meter finished={l.finished} total={l.total} />
                  </span>
                </a>
              </li>
            ))}
          </ul>
        </>
      )}
      {naming && <NameList title="Danh sách mới" yes="Tạo" onName={async (name) => go({ name: "lists", id: await api.addStudyList(name) })} onClose={() => setNaming(false)} />}
    </section>
  );
}

const where = (e: ListEntry) => (e.finished ? "Đã xong" : e.source?.progressIdx != null ? `Câu ${e.source.progressIdx + 1} / ${e.source.lineCount}` : "Chưa học");
const moved = (entries: ListEntry[], from: number, to: number) => {
  const next = [...entries];
  next.splice(to, 0, ...next.splice(from, 1));
  return next;
};

export function ListScreen({ id, importer }: { id: number; importer: Importer }) {
  const toast = useToast();
  const [view, setView] = useState<ListView | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [asking, setAsking] = useState<"name" | "delete" | null>(null);
  const [reading, setReading] = useState(false);
  const [unread, setUnread] = useState<string | null>(null);
  const load = useCallback(() => {
    api.studyList(id).then(
      (v) => {
        setView(v);
        setError(null);
      },
      (e) => setError(errorText(e)),
    );
  }, [id]);
  useEffect(load, [load]);

  // ---------- the order ----------

  const rows = useRef<HTMLOListElement>(null);
  const [dragged, setDragged] = useState<number | null>(null);
  const [place, setPlace] = useState("");
  const entries = view?.entries ?? [];
  const latest = useRef(entries);
  latest.current = entries;
  const show = (next: ListEntry[]) => {
    latest.current = next;
    setView((v) => v && { ...v, entries: next });
  };
  const keepOrder = () =>
    api.orderStudyList(id, latest.current.map((e) => e.id)).catch((e) => {
      toast(errorText(e));
      load();
    });
  const step = (at: number, by: number) => {
    const to = at + by;
    if (to < 0 || to >= entries.length) return;
    show(moved(entries, at, to));
    setPlace(`${entries[at].title}: vị trí ${to + 1} / ${entries.length}`);
    void keepOrder();
    // The row was moved in the page, which takes the focus away from it.
    requestAnimationFrame(() => rows.current?.children[to]?.querySelector<HTMLElement>(".grip")?.focus());
  };
  // Windows' own drag and drop belongs to files dropped on the app, so rows follow the pointer.
  const drag = (e: PointerEvent) => {
    if (dragged == null || !rows.current) return;
    const now = latest.current;
    const from = now.findIndex((x) => x.id === dragged);
    const boxes = [...rows.current.children].map((r) => r.getBoundingClientRect());
    let to = from;
    while (to > 0 && e.clientY < boxes[to - 1].top + boxes[to - 1].height / 2) to--;
    while (to < boxes.length - 1 && e.clientY > boxes[to + 1].top + boxes[to + 1].height / 2) to++;
    if (to === from) return;
    show(moved(now, from, to));
    rows.current.children[to].scrollIntoView({ block: "nearest" });
  };
  const drop = () => {
    if (dragged == null) return;
    setDragged(null);
    void keepOrder();
  };

  // ---------- the rest ----------

  const takeOut = async (e: ListEntry) => {
    try {
      await api.setEntryRemoved(e.id, true);
      load();
      toast(`Đã bỏ ${e.title} khỏi danh sách`, () => void api.setEntryRemoved(e.id, false).then(load, (e) => toast(errorText(e))));
    } catch (e) {
      toast(errorText(e));
    }
  };
  const update = async () => {
    setReading(true);
    setUnread(null);
    try {
      const { added, cutFrom } = await api.updatePlaylist(id);
      load();
      toast(cutFrom ? `Thêm ${added} video mới. Playlist có ${cutFrom} video, Torii chỉ đọc 500 video đầu` : added ? `Đã thêm ${added} video mới vào cuối danh sách` : "Playlist chưa có video mới");
    } catch (e) {
      setUnread(errorText(e));
    } finally {
      setReading(false);
    }
  };
  const remove = async () => {
    setAsking(null);
    try {
      await api.deleteStudyList(id);
      toast(`Đã xoá danh sách ${view?.name}. Các bài vẫn còn trong Thư viện.`);
      go({ name: "lists" });
    } catch (e) {
      toast(errorText(e));
    }
  };

  if (!view)
    return (
      <main className="page">
        {error ? (
          <Failed
            error={error}
            next={
              <a className="btn btn-quiet" href={href({ name: "lists" })}>
                Về các danh sách học
              </a>
            }
          />
        ) : (
          <Loading>Đang mở danh sách học</Loading>
        )}
      </main>
    );

  const finished = entries.filter((e) => e.finished).length;
  const next = entries.find((e) => !e.finished);
  return (
    <main className="page">
      <header className="list-head">
        <a className="small" href={href({ name: "lists" })}>
          Danh sách học
        </a>
        <h1>{view.name}</h1>
        {entries.length > 0 && (
          <div className="list-done">
            <span className="num">
              Xong {finished} / {entries.length} bài
            </span>
            <Meter finished={finished} total={entries.length} />
          </div>
        )}
        <div className="acts">
          {next && (
            <OpenEntry entry={next} list={id} importer={importer} className="btn btn-primary">
              <Icon name="play" />
              {finished > 0 || next.source?.progressIdx != null ? "Học tiếp" : "Bắt đầu học"}
            </OpenEntry>
          )}
          {entries.length > 0 && !next && <b>Bạn đã học hết danh sách này</b>}
          {view.playlist && (
            <button className="btn btn-quiet" type="button" disabled={reading} onClick={update}>
              <Icon name="replay" />
              {reading ? "Đang đọc playlist" : unread ? "Thử lại" : "Cập nhật"}
            </button>
          )}
          <button className="btn btn-quiet" type="button" onClick={() => setAsking("name")}>
            Đổi tên
          </button>
          <button className="btn btn-quiet" type="button" onClick={() => setAsking("delete")}>
            Xoá danh sách
          </button>
        </div>
        {view.playlist && view.readAt && <p className="muted small">Từ playlist YouTube, đọc lần cuối {new Date(view.readAt).toLocaleString("vi-VN", { dateStyle: "short", timeStyle: "short" })}</p>}
        {unread && (
          <p className="field-err" role="alert">
            <Icon name="warn" />
            <span>{unread}</span>
          </p>
        )}
      </header>
      {entries.length === 0 ? (
        <Empty
          icon="shelf"
          title="Danh sách này chưa có bài nào"
          action={
            <a className="btn btn-quiet" href={href({ name: "library" })}>
              Mở Thư viện
            </a>
          }
        >
          Trong Thư viện, bấm dấu cộng ở một bài để thêm vào đây.
        </Empty>
      ) : (
        <ol className="entries" aria-label="Các bài trong danh sách" ref={rows}>
          {entries.map((e, i) => (
            <li className={`entry${e.id === dragged ? " dragged" : ""}${e.finished ? " finished" : ""}`} key={e.id}>
              <button
                className="grip"
                type="button"
                aria-label={`Đổi vị trí ${e.title}, đang ở ${i + 1} / ${entries.length}. Dùng phím mũi tên lên, xuống`}
                title="Kéo để đổi vị trí, hoặc dùng phím mũi tên"
                onPointerDown={(p) => {
                  p.currentTarget.setPointerCapture(p.pointerId);
                  setDragged(e.id);
                }}
                onPointerMove={drag}
                onPointerUp={drop}
                onPointerCancel={drop}
                onKeyDown={(k) => {
                  const by = { ArrowUp: -1, ArrowDown: 1 }[k.key];
                  if (!by) return;
                  k.preventDefault();
                  step(i, by);
                }}
              >
                <span className="num">{i + 1}</span>
              </button>
              <OpenEntry entry={e} list={id} importer={importer} className="entry-open" label={`${e.source ? "Mở" : "Học"} ${e.title}`}>
                {e.source ? <Cover item={e.source} /> : <VideoCover id={e.videoId!} />}
                <span className="source-name">
                  <b lang="ja">{e.title}</b>
                  <span className="muted small">{[KIND[e.source?.kind ?? "youtube"].label, e.durationMs && fmtTime(e.durationMs)].filter(Boolean).join(" · ")}</span>
                </span>
                <span className="entry-where">
                  {e.finished && <Icon name="check" />}
                  {where(e)}
                </span>
              </OpenEntry>
              <button className="icon-btn" type="button" title="Bỏ khỏi danh sách" aria-label={`Bỏ ${e.title} khỏi danh sách`} onClick={() => takeOut(e)}>
                <Icon name="close" />
              </button>
            </li>
          ))}
        </ol>
      )}
      <p className="sr-only" aria-live="polite">
        {place}
      </p>
      {asking === "name" && (
        <NameList
          title="Đổi tên danh sách"
          name={view.name}
          yes="Lưu"
          onName={async (name) => {
            await api.renameStudyList(id, name);
            load();
          }}
          onClose={() => setAsking(null)}
        />
      )}
      {asking === "delete" && (
        <Confirm title={`Xoá danh sách “${view.name}”?`} body="Các bài, tiến độ và từ đã lưu vẫn còn trong Thư viện." yes="Xoá" no="Giữ lại" onYes={remove} onNo={() => setAsking(null)} />
      )}
    </main>
  );
}
