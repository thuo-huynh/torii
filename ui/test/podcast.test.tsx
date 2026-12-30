// Podcasts: finding one, following it, studying an Episode.
import { screen, waitFor, within } from "@testing-library/react";
import { expect, test } from "vitest";
import type { Downloading, Episode, Podcast } from "../src/types";
import { currentLine, fails, modelsWithout, openApp } from "./app";
import * as fixtures from "./fixtures";
import { audio, media } from "./media";

const FEED = "https://example.com/feed.xml?a=1&b=2";
const AT = `#/podcasts/${encodeURIComponent(FEED)}`;
const episode = (key: string, title: string, more: Partial<Episode> = {}): Episode => ({ key, title, durationMs: 905_000, publishedAt: "2026-12-20T03:00:00Z", hasAudio: true, hasTranscript: false, isNew: false, sourceId: null, ...more });
const show = (more: Partial<Podcast> = {}): Podcast => ({ feed: FEED, title: "やさしい日本語", author: "山田", art: null, about: "ゆっくり<b>話します", followed: false, readAt: null, more: false, episodes: [episode("k2", "京都の話"), episode("k1", "電車の話")], ...more });
const opened = (more: Partial<Podcast> = {}) => ({ podcast: null, read_podcast: () => show(more) });
const progress = (more: Partial<Downloading> = {}): Downloading => ({ key: "k2", title: "京都の話", sourceId: null, running: true, done: 5_000_000, total: 10_000_000, ...more });
const finished = (more = {}) => ({ key: "k2", title: "京都の話", sourceId: 7, shifted: false, error: null, ...more });
const audioOnly = (more = {}) => fixtures.study({ id: 7, kind: "podcast", title: "京都の話", podcast: "やさしい日本語", mediaPath: "C:\\data\\episodes\\k2.m4a", ...more });

test("dán link RSS thì mở podcast đó, nút quay lại về trang Podcast", async () => {
  const { user, calls } = await openApp("#/podcasts", opened());
  await user.type(screen.getByRole("searchbox", { name: "Tên podcast hoặc link" }), FEED);
  await user.click(screen.getByRole("button", { name: "Mở" }));
  expect(await screen.findByRole("heading", { name: "やさしい日本語" })).toBeTruthy();
  expect(calls("read_podcast")).toEqual([{ link: FEED, older: false }]);
  expect(screen.getByText("ゆっくり<b>話します")).toBeTruthy();
  const [first, second] = within(screen.getByRole("list", { name: "Các tập" })).getAllByRole("listitem");
  expect(first.textContent).toMatch(/京都の話.*20\/12\/2026 · 15:05/);
  expect(second.textContent).toContain("電車の話");
  await user.click(screen.getByRole("button", { name: "Quay lại" }));
  expect(await screen.findByRole("heading", { name: "Podcast" })).toBeTruthy();
});

test("lọc tập theo tên", async () => {
  const { user } = await openApp(AT, opened());
  await user.type(await screen.findByRole("searchbox", { name: "Lọc tập theo tên" }), "電車");
  expect(screen.queryByText("京都の話")).toBeNull();
  expect(screen.getByText("電車の話")).toBeTruthy();
});

test("tìm theo tên, và kết quả của lần gõ cũ không đè lên lần gõ mới", async () => {
  let old: (f: unknown) => void = () => {};
  const found = (title: string) => [{ feed: `https://example.com/${title}`, title, author: "A", art: null }];
  const { user } = await openApp("#/podcasts", { search_podcasts: ({ name }: { name: string }) => (name === "cũ" ? new Promise((r) => (old = r)) : found("新しい")) });
  const box = screen.getByRole("searchbox", { name: "Tên podcast hoặc link" });
  await user.type(box, "cũ{Enter}");
  await user.clear(box);
  await user.type(box, "mới{Enter}");
  const results = await screen.findByRole("region", { name: "Kết quả tìm podcast" });
  expect(await within(results).findByRole("link", { name: /新しい/ })).toBeTruthy();
  old(found("古い"));
  await new Promise((r) => setTimeout(r));
  expect(within(results).queryByRole("link", { name: /古い/ })).toBeNull();
});

test("danh bạ lỗi thì chỉ khối kết quả báo lỗi; không có kết quả thì gợi ý", async () => {
  const answers = { search_podcasts: fails("Danh bạ podcast không trả lời.") as () => unknown, search_channels: [], podcasts: { followed: [{ feed: FEED, title: "やさしい日本語", author: "山田", art: null, readAt: "2026-12-20T03:00:00Z", newCount: 0 }], newEpisodes: [], starters: [] } };
  const { user } = await openApp("#/podcasts", answers);
  await user.type(screen.getByRole("searchbox", { name: "Tên podcast hoặc link" }), "日本語{Enter}");
  expect((await screen.findByRole("alert")).textContent).toContain("Danh bạ podcast không trả lời.");
  expect(screen.getByRole("link", { name: /やさしい日本語/ })).toBeTruthy();
  answers.search_podcasts = () => [];
  await user.click(screen.getByRole("button", { name: "Thử lại" }));
  expect(await screen.findByText(/Thử tên khác.*dán link RSS/)).toBeTruthy();
});

const CHANNEL = "https://www.youtube.com/channel/UCmpkIzF3xFzhPez7gXOyhVg";
const AT_CHANNEL = `#/podcasts/${encodeURIComponent(CHANNEL)}`;
const channel = (more: Partial<Podcast> = {}) => show({ feed: CHANNEL, title: "ことばのラジオ", author: "@kotoba", more: true, episodes: [episode("NZWJNzVVqak", "言葉の話")], ...more });

test("tìm một lần ra cả podcast lẫn kênh YouTube, bên này lỗi thì bên kia vẫn dùng được", async () => {
  const answers = { search_podcasts: fails("Apple chưa trả lời.") as () => unknown, search_channels: () => [{ feed: CHANNEL, title: "ことばのラジオ", author: "@kotoba", art: null }] };
  const { user, calls } = await openApp("#/podcasts", answers);
  await user.type(screen.getByRole("searchbox", { name: "Tên podcast hoặc link" }), "ことば{Enter}");
  const channels = await screen.findByRole("region", { name: "Kênh YouTube" });
  expect((await within(channels).findByRole("link", { name: /ことばのラジオ.*YouTube/ })).getAttribute("href")).toBe(AT_CHANNEL);
  const podcasts = screen.getByRole("region", { name: "Podcast" });
  expect(within(podcasts).getByRole("alert").textContent).toContain("Apple chưa trả lời.");
  answers.search_podcasts = () => [];
  await user.click(within(podcasts).getByRole("button", { name: "Thử lại" }));
  expect(await within(podcasts).findByText(/Không có podcast nào/)).toBeTruthy();
  expect(calls("search_channels")).toEqual([{ name: "ことば" }]);
});

test("nhiều kết quả thì mỗi bên hiện một hàng trước, bấm mới hiện hết", async () => {
  const many = Array.from({ length: 12 }, (_, i) => ({ feed: `https://example.com/${i}`, title: `番組${i}`, author: "A", art: null }));
  const { user } = await openApp("#/podcasts", { search_podcasts: many, search_channels: [] });
  await user.type(screen.getByRole("searchbox", { name: "Tên podcast hoặc link" }), "番組{Enter}");
  const podcasts = await screen.findByRole("region", { name: "Podcast" });
  expect(await within(podcasts).findAllByRole("link")).toHaveLength(5);
  await user.click(within(podcasts).getByRole("button", { name: "Xem thêm 7 kết quả" }));
  expect(within(podcasts).getAllByRole("link")).toHaveLength(12);
});

test("dán link kênh có tên thì mở đúng kênh đó", async () => {
  const { user, calls } = await openApp("#/podcasts", { podcast: ({ feed }: { feed: string }) => (feed === CHANNEL ? channel() : null), read_podcast: () => channel() });
  await user.type(screen.getByRole("searchbox", { name: "Tên podcast hoặc link" }), "youtube.com/@kotoba");
  await user.click(screen.getByRole("button", { name: "Mở" }));
  expect(await screen.findByRole("heading", { name: "ことばのラジオ" })).toBeTruthy();
  expect(location.hash).toBe(AT_CHANNEL);
  expect(calls("read_podcast")[0]).toEqual({ link: "https://youtube.com/@kotoba", older: false });
});

test("kênh nhiều video thì tải thêm được, và nói rõ đang lọc trong phần đã tải", async () => {
  const all = [episode("NZWJNzVVqak", "言葉の話"), episode("tVNF4gWoDHU", "古い話", { publishedAt: null })];
  const { user, calls } = await openApp(AT_CHANNEL, { podcast: null, read_podcast: ({ older }: { older: boolean }) => (older ? channel({ more: false, episodes: all }) : channel()) });
  await user.type(await screen.findByRole("searchbox", { name: "Lọc tập theo tên" }), "古い");
  expect(screen.getByText("Mới lọc trong 1 tập đã tải.")).toBeTruthy();
  await user.click(screen.getByRole("button", { name: "Tải thêm tập cũ" }));
  expect(await screen.findByText("古い話")).toBeTruthy();
  expect(screen.queryByRole("button", { name: "Tải thêm tập cũ" })).toBeNull();
  expect(calls("read_podcast").at(-1)).toEqual({ link: CHANNEL, older: true });
});

test("học một tập của kênh YouTube thì mở như khi dán link video", async () => {
  let ready: (id: number) => void = () => {};
  const { user, calls } = await openApp(AT_CHANNEL, { podcast: null, read_podcast: () => channel(), add_youtube: () => new Promise((r) => (ready = r)), study: fixtures.study({ id: 7, kind: "youtube", title: "言葉の話", mediaPath: "NZWJNzVVqak" }) });
  expect(screen.queryByRole("button", { name: /^Giới thiệu/ })).toBeNull();
  await user.click(await screen.findByRole("button", { name: "Học 言葉の話" }));
  expect(await screen.findByText(/Đang lấy phụ đề từ YouTube/)).toBeTruthy();
  expect(calls("add_youtube")).toEqual([{ link: "https://www.youtube.com/watch?v=NZWJNzVVqak" }]);
  expect(calls("study_episode")).toEqual([]);
  ready(7);
  expect((await currentLine()).textContent).toContain("今日");
});

test("chưa có phần lấy phụ đề YouTube thì chờ nó, lỗi thì thử lại được", async () => {
  const { user, calls } = await openApp(AT_CHANNEL, { podcast: null, read_podcast: () => channel(), models: modelsWithout("ytdlp") });
  await user.click(await screen.findByRole("button", { name: "Học 言葉の話" }));
  expect(await screen.findByText(/Đang chờ phần lấy phụ đề YouTube/)).toBeTruthy();
  expect(calls("add_youtube")).toEqual([]);
});

test("link không phải feed thì nói lý do và thử lại được", async () => {
  let ok = false;
  const { user } = await openApp(AT, { podcast: null, read_podcast: () => (ok ? show() : fails("Link này không phải podcast.")()) });
  expect((await screen.findByRole("alert")).textContent).toContain("Link này không phải podcast.");
  ok = true;
  await user.click(screen.getByRole("button", { name: "Thử lại" }));
  expect(await screen.findByRole("heading", { name: "やさしい日本語" })).toBeTruthy();
});

test("mất mạng thì podcast đang theo dõi vẫn có danh sách của lần đọc trước", async () => {
  await openApp(AT, { podcast: show({ followed: true, readAt: "2026-12-20T03:00:00Z" }), read_podcast: fails("Không có mạng.") });
  expect((await screen.findByRole("alert")).textContent).toContain("Không có mạng. Bên dưới là danh sách của lần đọc trước.");
  expect(screen.getByText("京都の話")).toBeTruthy();
  expect(screen.getByText(/Đọc lần cuối lúc .*20\/12\/2026/)).toBeTruthy();
});

test("theo dõi và bỏ theo dõi", async () => {
  let followed = false;
  const { user, calls } = await openApp(AT, {
    podcast: () => show({ followed }),
    read_podcast: () => show({ followed }),
    follow_podcast: () => void (followed = true),
    unfollow_podcast: () => void (followed = false),
  });
  await user.click(await screen.findByRole("button", { name: "Theo dõi" }));
  await user.click(await screen.findByRole("button", { name: "Bỏ theo dõi" }));
  expect(await screen.findByRole("button", { name: "Theo dõi" })).toBeTruthy();
  expect(calls("follow_podcast")).toEqual([{ feed: FEED }]);
  expect(calls("unfollow_podcast")).toEqual([{ feed: FEED }]);
});

test("tập mới có dấu, mở podcast ra xem rồi thì được tính là đã xem", async () => {
  const { calls } = await openApp(AT, { podcast: null, read_podcast: show({ followed: true, episodes: [episode("k2", "京都の話", { isNew: true }), episode("k1", "電車の話")] }) });
  const [first, second] = within(await screen.findByRole("list", { name: "Các tập" })).getAllByRole("listitem");
  expect(within(first).getByText("Mới")).toBeTruthy();
  expect(within(second).queryByText("Mới")).toBeNull();
  expect(calls("episodes_seen")).toEqual([{ feed: FEED }]);
});

test("trang Podcast liệt kê tập mới và làm mới được", async () => {
  let fresh = false;
  const { user, calls } = await openApp("#/podcasts", {
    podcasts: () => ({ followed: [{ feed: FEED, title: "やさしい日本語", author: "山田", art: null, readAt: "2026-12-20T03:00:00Z", newCount: fresh ? 1 : 0 }], newEpisodes: fresh ? [{ ...episode("k9", "新しい話", { isNew: true }), feed: FEED, podcast: "やさしい日本語", art: null }] : [], starters: [] }),
    refresh_podcasts: () => ((fresh = true), 1),
    episodes_seen: () => void (fresh = false),
  });
  await user.click(await screen.findByRole("button", { name: "Làm mới" }));
  expect(await screen.findByText("新しい話")).toBeTruthy();
  expect(screen.getByText("Không đọc được 1 podcast. Danh sách cũ vẫn còn.")).toBeTruthy();
  await user.click(screen.getByRole("button", { name: "Đánh dấu đã xem" }));
  await waitFor(() => expect(screen.queryByText("新しい話")).toBeNull());
  expect(calls("episodes_seen")).toEqual([{ feed: null }]);
});

test("tập chỉ có video không học được, tập đã học thì mở thẳng, phần giới thiệu mở khi cần", async () => {
  const { user } = await openApp(AT, { ...opened({ episodes: [episode("v", "映像", { hasAudio: false }), episode("s", "前の話", { sourceId: 7, hasTranscript: true })] }), episode_notes: "お寺の話です" });
  expect(await screen.findByText("Chỉ có video")).toBeTruthy();
  expect(screen.queryByRole("button", { name: /^Học/ })).toBeNull();
  expect((screen.getByRole("link", { name: "Mở 前の話" })).getAttribute("href")).toBe("#/study/7");
  expect(screen.getByText("Có lời thoại")).toBeTruthy();
  await user.click(screen.getByRole("button", { name: "Giới thiệu tập 映像" }));
  expect(await screen.findByText("お寺の話です")).toBeTruthy();
});

test("bấm Học thì tải, xong thì mở màn Học với âm thanh của tập", async () => {
  const { user, calls, emit } = await openApp(AT, { ...opened(), study_episode: null, study: audioOnly() });
  await user.click(await screen.findByRole("button", { name: "Học 京都の話" }));
  expect(calls("study_episode")).toEqual([{ feed: FEED, key: "k2" }]);
  expect(screen.getByText("Đang chờ tới lượt tải")).toBeTruthy();
  await emit("episode-progress", progress());
  expect((screen.getByRole("progressbar", { name: "Tải 京都の話" })).getAttribute("aria-valuenow")).toBe("50");
  await emit("episode-done", finished());
  expect((await currentLine()).textContent).toContain("今日");
  expect(screen.getByText(/やさしい日本語/)).toBeTruthy();
  expect(audio().src).toContain("k2.m4a");
  await user.click(screen.getByRole("button", { name: /^Phát/ }));
  expect(media.played.at(-1)).toContain("k2.m4a");
});

test("dừng tải được, lỗi thì nói lý do và thử lại được", async () => {
  const { user, calls, emit } = await openApp(AT, { ...opened(), study_episode: null });
  await user.click(await screen.findByRole("button", { name: "Học 京都の話" }));
  await emit("episode-progress", progress());
  await user.click(screen.getByRole("button", { name: "Dừng tải 京都の話" }));
  expect(calls("stop_episode")).toEqual([{ key: "k2" }]);
  await emit("episode-done", finished({ sourceId: null }));
  await user.click(screen.getByRole("button", { name: "Học 京都の話" }));
  await emit("episode-done", finished({ sourceId: null, error: "Ổ đĩa đã đầy." }));
  expect(screen.getByRole("alert").textContent).toContain("Ổ đĩa đã đầy.");
  await user.click(screen.getByRole("button", { name: "Thử lại 京都の話" }));
  expect(calls("study_episode")).toHaveLength(3);
  expect(screen.queryByRole("alert")).toBeNull();
});

test("đang ở màn khác khi tải xong thì hiện thông báo có nút Mở", async () => {
  const { user, emit } = await openApp("#/words", { study: audioOnly() });
  await emit("episode-done", finished());
  expect(location.hash).toBe("#/words");
  await user.click(screen.getByRole("button", { name: "Mở" }));
  expect(location.hash).toBe("#/study/7");
});

test("chưa có ffmpeg thì chờ nó rồi tự tải tập", async () => {
  let ready = false;
  const { user, calls, emit } = await openApp(AT, { ...opened(), study_episode: null, models: () => (ready ? modelsWithout() : modelsWithout("ffmpeg")) });
  await user.click(await screen.findByRole("button", { name: "Học 京都の話" }));
  expect(await screen.findByText(/Đang chờ bộ xử lý âm thanh/)).toBeTruthy();
  expect(calls("study_episode")).toEqual([]);
  ready = true;
  await emit("model-done", { id: "ffmpeg", error: null });
  await waitFor(() => expect(calls("study_episode")).toHaveLength(1));
});

test("tập chưa có lời thì tự tạo phụ đề, và không gọi nó là video", async () => {
  const { calls, container } = await openApp("#/study/7", { study: { ...audioOnly({ jaOrigin: null }), lines: [] } });
  await waitFor(() => expect(calls("make_captions")).toEqual([{ sourceId: 7 }]));
  expect(screen.getByRole("heading", { name: "Tập này chưa có phụ đề tiếng Nhật" })).toBeTruthy();
  expect(container.querySelector(".study")?.textContent ?? "").not.toMatch(/video/i);
});

test("âm thanh mất thì báo, tải lại được, và câu vẫn đọc được", async () => {
  let gone = true;
  const { user, calls, emit } = await openApp("#/study/7", { study: () => audioOnly({ audioMissing: gone }) });
  expect(await screen.findByText("Âm thanh của tập này không còn trên máy.")).toBeTruthy();
  expect((await currentLine()).textContent).toContain("今日");
  expect(calls("make_captions")).toEqual([]);
  await user.click(screen.getByRole("button", { name: "Tải lại âm thanh" }));
  expect(calls("episode_audio_again")).toEqual([{ sourceId: 7 }]);
  await emit("episode-progress", progress({ sourceId: 7 }));
  expect((screen.getByRole("progressbar", { name: "Tải 京都の話" })).getAttribute("aria-valuenow")).toBe("50");
  gone = false;
  await emit("episode-done", finished({ shifted: true }));
  await waitFor(() => expect(audio().src).toContain("k2.m4a"));
  expect(screen.getByText(/Âm thanh vừa tải lại dài khác lần trước/)).toBeTruthy();
  await user.click(screen.getByRole("button", { name: "Đã hiểu" }));
  expect(screen.queryByText(/dài khác lần trước/)).toBeNull();
});

test("ôn từ lưu từ podcast phát đoạn gốc, không đọc bằng giọng máy", async () => {
  const card = fixtures.card();
  const { user, calls } = await openApp("#/review", { review_queue: [{ ...card, example: { ...card.example!, sourceKind: "podcast" } }], clip: { sourceId: 7, mediaPath: "C:\\data\\k2.m4a", startMs: 1000, endMs: 3000 } });
  await user.click(await screen.findByRole("button", { name: /Hiện đáp án/ }));
  await waitFor(() => expect(media.played.at(-1)).toContain("k2.m4a"));
  expect(calls("speak")).toEqual([]);
});

test("thư viện lọc được podcast, và xoá tập nói rõ là xoá cả âm thanh", async () => {
  const { user } = await openApp("#/library", { home: fixtures.home({ library: [fixtures.item(), fixtures.item({ id: 7, kind: "podcast", title: "京都の話", jaOrigin: "feed" })] }) });
  await user.click(screen.getByRole("radio", { name: "Podcast" }));
  const list = screen.getByRole("list", { name: "Thư viện" });
  expect(within(list).getAllByRole("listitem")).toHaveLength(1);
  expect(list.textContent).toContain("Nhật từ lời thoại của podcast");
  await user.click(screen.getByRole("button", { name: "Xoá 京都の話 khỏi thư viện" }));
  expect(screen.getByRole("alertdialog").textContent).toContain("Âm thanh đã tải cũng bị xoá");
});
