import { useCallback, useEffect, useState } from "react";
import { api, errorText, onEvent } from "../api";
import { Icon } from "../Icons";
import { formatBytes } from "../lib";
import type { Update } from "../types";
import { useToast } from "../ui";
import { Head, Row } from "./Controls";

/** Settings, "Cập nhật". Looks for a newer version when opened; installs it only when told to (ADR 0022). */
export function UpdateTab() {
  const toast = useToast();
  const [update, setUpdate] = useState<Update | null>(null);
  const [checking, setChecking] = useState(true);
  const [error, setError] = useState<string | null>(null);
  /** Null while nothing is being installed. */
  const [progress, setProgress] = useState<{ done: number; total: number } | null>(null);

  const check = useCallback(async () => {
    setChecking(true);
    setError(null);
    try {
      const u = await api.checkUpdate();
      setUpdate(u);
      if (u.installing) setProgress((p) => p ?? { done: 0, total: u.newest?.size ?? 0 });
    } catch (e) {
      setUpdate(null);
      setError(errorText(e));
    } finally {
      setChecking(false);
    }
  }, []);
  useEffect(() => {
    const offP = onEvent<{ done: number; total: number }>("update-progress", setProgress);
    const offF = onEvent<string>("update-failed", (e) => {
      setProgress(null);
      setError(e);
    });
    check();
    return () => {
      offP();
      offF();
    };
  }, [check]);

  const install = async () => {
    setError(null);
    setProgress({ done: 0, total: update?.newest?.size ?? 0 });
    try {
      await api.installUpdate();
    } catch (e) {
      setProgress(null);
      setError(errorText(e));
    }
  };
  const openPage = () => api.openRelease().catch((e) => toast(errorText(e)));

  const newest = update?.newest;
  const pct = progress?.total ? Math.min(100, Math.round((progress.done / progress.total) * 100)) : 0;
  return (
    <section>
      <Head title="Phiên bản" note={update && `Torii ${update.current}`} />
      {checking ? (
        <Row name="Đang kiểm tra bản mới">
          <span className="spinner" role="status" aria-label="Đang kiểm tra bản mới" />
        </Row>
      ) : newest && progress ? (
        <Row
          name={pct === 100 ? "Đang mở bộ cài" : `Đang tải bản ${newest.version}`}
          hint={pct === 100 ? "Torii sẽ đóng, rồi tự mở lại khi cài xong." : `${formatBytes(progress.done)} / ${formatBytes(progress.total)}. Tải xong Torii sẽ đóng để cài, rồi tự mở lại.`}
        >
          <span className="meter update-meter" role="progressbar" aria-label="Đã tải bản mới" aria-valuenow={pct} aria-valuemin={0} aria-valuemax={100}>
            <span style={{ width: `${pct}%` }} />
          </span>
        </Row>
      ) : newest ? (
        <Row
          name={`Có bản ${newest.version}`}
          hint={
            update.canInstall
              ? `Tải ${formatBytes(newest.size ?? 0)}. Torii sẽ đóng để cài rồi tự mở lại. Thư viện, từ đã lưu và cài đặt giữ nguyên.`
              : "Bản đang dùng không tự cập nhật được. Tải file mới về thay cho bản này, dữ liệu của bạn vẫn giữ nguyên."
          }
        >
          <div className="acts">
            {update.canInstall ? (
              <>
                <button className="btn btn-quiet" type="button" onClick={openPage}>
                  Có gì mới
                </button>
                <button className="btn btn-primary" type="button" onClick={install}>
                  <Icon name="download" />
                  Cập nhật
                </button>
              </>
            ) : (
              <button className="btn btn-primary" type="button" onClick={openPage}>
                Mở trang tải
              </button>
            )}
          </div>
        </Row>
      ) : (
        <Row name={update ? "Bạn đang dùng bản mới nhất" : "Chưa kiểm tra được"} hint="Torii chỉ hỏi GitHub khi bạn mở mục này.">
          <button className="btn btn-quiet" type="button" onClick={check}>
            <Icon name="replay" />
            {update ? "Kiểm tra lại" : "Thử lại"}
          </button>
        </Row>
      )}
      {error && (
        <p className="note bad" role="alert">
          {error}
        </p>
      )}
    </section>
  );
}
