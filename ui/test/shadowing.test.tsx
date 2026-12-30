// Recording yourself in Shadowing: the microphone, MediaRecorder and Web Audio are faked here
// because jsdom has none of them.
import { act, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { openApp } from "./app";
import { video } from "./media";

/** How loud the learner speaks, and whether the microphone was let go. */
let loud = 0;
let open = 0;
let allow: () => Promise<void> = async () => {};

class FakeRecorder {
  state = "inactive";
  ondataavailable = (_: unknown) => {};
  onstop = () => {};
  start() {
    this.state = "recording";
  }
  stop() {
    this.state = "inactive";
    queueMicrotask(() => {
      this.ondataavailable({ data: new Blob(["tiếng"]) });
      this.onstop();
    });
  }
}
class FakeAudio {
  resume = async () => {};
  close = async () => {};
  createAnalyser = () => ({ fftSize: 0, getFloatTimeDomainData: (d: Float32Array) => d.fill(loud) });
  createMediaStreamSource = () => ({ connect() {} });
}

beforeEach(() => {
  loud = 0.2;
  open = 0;
  allow = async () => {};
  vi.stubGlobal("MediaRecorder", FakeRecorder);
  vi.stubGlobal("AudioContext", FakeAudio);
  vi.stubGlobal("fetch", async () => Promise.reject(new Error("không có tệp")));
  Object.defineProperty(navigator, "mediaDevices", {
    configurable: true,
    value: {
      getUserMedia: async () => {
        await allow();
        open++;
        return { getTracks: () => [{ stop: () => void open-- }] };
      },
    },
  });
});
afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

/** Rust's side: a list of Recordings per Line, newest first. */
async function shadowing(first: Record<number, number[]> = {}) {
  const kept: Record<number, number[]> = first;
  let next = 100;
  const app = await openApp("#/study/1/12", {
    recordings: ({ lineId }: { lineId: number }) => (kept[lineId] ?? []).map((id) => ({ id, path: `C:\\rec\\${id}.webm` })),
    save_recording: ({ lineId }: { lineId: number }) => {
      kept[lineId] = [++next, ...(kept[lineId] ?? [])].slice(0, 3);
      return { id: next, path: `C:\\rec\\${next}.webm` };
    },
    delete_recording: ({ id }: { id: number }) => {
      for (const k of Object.keys(kept)) kept[+k] = kept[+k].filter((x) => x !== id);
      return null;
    },
  });
  await app.user.click(screen.getByRole("tab", { name: "Shadowing" }));
  return { ...app, kept };
}
const button = (name: string | RegExp) => screen.getByRole("button", { name });
const takes = () => within(screen.queryByRole("list", { name: "Bản ghi của bạn" }) ?? document.createElement("ul")).queryAllByRole("listitem").length;

test("xoá một bản ghi: mất ngay, hoàn tác được, và chưa xoá thật khi còn hoàn tác được", async () => {
  const { user, calls } = await shadowing({ 12: [3, 2, 1] });
  await waitFor(() => expect(takes()).toBe(3));
  await user.click(button("Xoá bản ghi trước 1"));
  expect(takes()).toBe(2);
  expect(calls("delete_recording")).toEqual([]);
  await user.click(button("Hoàn tác"));
  await waitFor(() => expect(takes()).toBe(3));
  expect(calls("delete_recording")).toEqual([]);
});

test("hết thời gian hoàn tác thì bản ghi bị xoá thật", async () => {
  const { user, kept } = await shadowing({ 12: [3, 2, 1] });
  await waitFor(() => expect(takes()).toBe(3));
  vi.useFakeTimers({ shouldAdvanceTime: true });
  await user.click(button("Xoá bản ghi mới nhất"));
  await act(async () => void vi.advanceTimersByTime(5100));
  expect(kept[12]).toEqual([2, 1]);
  expect(takes()).toBe(2);
});

test("xoá rồi rời Shadowing thì bản ghi không hiện lại", async () => {
  const { user } = await shadowing({ 12: [3, 2] });
  await waitFor(() => expect(takes()).toBe(2));
  await user.click(button("Xoá bản ghi mới nhất"));
  await user.click(screen.getByRole("tab", { name: "Xem" }));
  await user.click(screen.getByRole("tab", { name: "Shadowing" }));
  await waitFor(() => expect(takes()).toBe(1));
  await user.click(button("Hoàn tác"));
  await waitFor(() => expect(takes()).toBe(2));
});

test("xoá một bản rồi ghi bản mới thì không mất thêm bản cũ nào", async () => {
  const { user, kept } = await shadowing({ 12: [3, 2, 1] });
  await waitFor(() => expect(takes()).toBe(3));
  await user.click(button("Xoá bản ghi trước 1"));
  await user.click(button(/^Ghi âm/));
  await user.click(await screen.findByRole("button", { name: /^Dừng ghi/ }));
  await waitFor(() => expect(kept[12]).toEqual([101, 3, 1]));
  await waitFor(() => expect(takes()).toBe(3));
});

test("đang thu thì thấy sóng âm và thời gian; dừng thì bản ghi được lưu và micro tắt", async () => {
  const { user, container, kept } = await shadowing();
  await user.click(button(/^Ghi âm/));
  await waitFor(() => expect(Math.max(...[...container.querySelectorAll(".live rect")].map((b) => Number(b.getAttribute("height"))))).toBeGreaterThan(5));
  expect(container.querySelector(".live")!.textContent).toBe("0:00");
  expect(open).toBe(1);
  await user.click(button(/^Dừng ghi/));
  await waitFor(() => expect(kept[12]).toEqual([101]));
  await waitFor(() => expect(takes()).toBe(1));
  expect(container.querySelector(".live")).toBeNull();
  expect(open).toBe(0);
});

test("Huỷ bỏ bản đang thu và giữ nguyên các bản cũ", async () => {
  const { user, calls } = await shadowing({ 12: [3, 2, 1] });
  await user.click(button(/^Ghi âm/));
  await user.click(await screen.findByRole("button", { name: "Huỷ" }));
  await waitFor(() => expect(button(/^Ghi âm/)).toBeTruthy());
  expect(calls("save_recording")).toEqual([]);
  expect(takes()).toBe(3);
  expect(open).toBe(0);
});

test("2 giây không có tiếng thì nhắc kiểm tra micro, có tiếng thì thôi", async () => {
  loud = 0.001;
  const { user } = await shadowing();
  await user.click(button(/^Ghi âm/));
  expect(screen.queryByText(/Chưa nghe thấy tiếng/)).toBeNull();
  await screen.findByText(/Chưa nghe thấy tiếng/, undefined, { timeout: 3000 });
  loud = 0.2;
  await waitFor(() => expect(screen.queryByText(/Chưa nghe thấy tiếng/)).toBeNull());
});

test("bấm ghi âm thì video dừng", async () => {
  const { user } = await shadowing();
  await act(async () => void video().play());
  await user.click(button(/^Ghi âm/));
  expect(video().paused).toBe(true);
});

test("chuyển câu khi đang thu: bản ghi thuộc câu cũ và không hiện ở câu mới", async () => {
  const { user, kept } = await shadowing();
  await user.click(button(/^Ghi âm/));
  await screen.findByRole("button", { name: /^Dừng ghi/ });
  await user.click(button("Câu sau"));
  await waitFor(() => expect(kept[12]).toEqual([101]));
  expect(button(/^Ghi âm/)).toBeTruthy();
  expect(takes()).toBe(0);
  expect(open).toBe(0);
  await user.click(button("Câu trước"));
  await waitFor(() => expect(takes()).toBe(1));
});

test("chuyển câu khi Windows còn đang hỏi quyền micro thì không thu gì", async () => {
  let yes = () => {};
  allow = () => new Promise((r) => (yes = r));
  const { user, calls } = await shadowing();
  await user.click(button(/^Ghi âm/));
  await user.click(button("Câu sau"));
  await act(async () => yes());
  expect(open).toBe(0);
  expect(button(/^Ghi âm/)).toBeTruthy();
  expect(calls("save_recording")).toEqual([]);
});
