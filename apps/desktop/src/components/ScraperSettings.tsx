import { Button, cn, Dialog, IconButton, Input, Segmented, Spinner, toast } from "@cinebox/ui";
import { useQueryClient } from "@tanstack/react-query";
import { Cookie, Pencil, Radio } from "lucide-react";
import { type ReactNode, useEffect, useState } from "react";
import { rpc } from "../api/client";
import { useScraperKinds, useScrapers } from "../api/hooks";
import type { HttpConfig, ScraperKind, ScraperRow } from "../api/types";
import { ReorderList } from "./ReorderList";

/*
 * 刮削器设置：启用、优先级（拖动排序，越靠上越优先）、修改（含网络代理）、测试连接。
 * 刮削器是程序内置的，每种一个，不能新建或删除（各家协议差异大，只能在程序里适配）。
 * 每种刮削器的专属设置由后端的字段描述生成表单（scrapers.kinds），新增类型不需要改这里。
 */
export function ScraperSettings() {
  const qc = useQueryClient();
  const list = useScrapers();
  const kinds = useScraperKinds();
  const [editing, setEditing] = useState<ScraperRow | null>(null);
  const [order, setOrder] = useState<ScraperRow[]>([]);
  useEffect(() => setOrder(list.data ?? []), [list.data]);
  const refresh = () => qc.invalidateQueries({ queryKey: ["scrapers"] });

  const reorder = async (items: ScraperRow[]) => {
    setOrder(items);
    await rpc("scrapers.reorder", { ids: items.map((x) => x.id) }).catch((e) =>
      toast.error((e as Error).message),
    );
    refresh();
  };

  return (
    <div className="flex flex-col gap-3 px-5 py-4">
      <div className="text-caption text-tertiary">
        刮削时按从上到下的顺序依次查询，同一字段取第一个有结果的刮削器。拖动左侧把手调整优先级。每次刮削时也可以临时调整。
      </div>
      {order.length === 0 ? (
        <div className="py-4 text-center text-caption text-tertiary">还没有刮削器</div>
      ) : (
        <ReorderList
          items={order}
          getKey={(x) => x.id}
          onReorder={reorder}
          render={(s) => (
            <div className="flex items-center gap-3">
              <Toggle
                on={s.enabled}
                label={s.enabled ? "已启用" : "已停用"}
                onChange={async (v) => {
                  await rpc("scrapers.update", { id: s.id, enabled: v });
                  refresh();
                }}
              />
              <div className="min-w-0 flex-1">
                <div className={cn("text-body font-medium", !s.enabled && "text-tertiary")}>{s.name}</div>
                <div className="truncate text-micro text-tertiary">
                  {kinds.data?.find((k) => k.kind === s.kind)?.name ?? s.kind} ·{" "}
                  {s.http.proxy.mode === "none"
                    ? "直连"
                    : s.http.proxy.mode === "system"
                      ? "系统代理"
                      : `代理 ${s.http.proxy.url}`}{" "}
                  · 间隔 {s.http.intervalMs} 毫秒
                  {Object.values(s.secretsSet ?? {}).some((v) => !v) && (
                    <span className="text-warning"> · 未填写密钥</span>
                  )}
                </div>
              </div>
              <TestButton id={s.id} />
              <IconButton size="sm" label="修改" onClick={() => setEditing(s)}>
                <Pencil />
              </IconButton>
            </div>
          )}
        />
      )}
      {editing && kinds.data && (
        <ScraperDialog
          kinds={kinds.data}
          initial={editing}
          onClose={() => setEditing(null)}
          onSaved={() => {
            refresh();
            setEditing(null);
          }}
        />
      )}
    </div>
  );
}

function TestButton({ id }: { id: number }) {
  const [busy, setBusy] = useState(false);
  return (
    <Button
      size="sm"
      variant="ghost"
      icon={busy ? <Spinner className="size-3.5" /> : <Radio />}
      disabled={busy}
      onClick={async () => {
        setBusy(true);
        try {
          const r = await rpc<{ ok: boolean; message: string }>("scrapers.test", { id });
          r.ok ? toast.success(r.message) : toast.error(`连接失败：${r.message}`);
        } catch (e) {
          toast.error((e as Error).message);
        } finally {
          setBusy(false);
        }
      }}
    >
      测试
    </Button>
  );
}

export function Toggle({
  on,
  onChange,
  label,
}: {
  on: boolean;
  onChange: (v: boolean) => void;
  label: string;
}) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={on}
      aria-label={label}
      title={label}
      onClick={() => onChange(!on)}
      className="shrink-0"
    >
      <span
        className={cn(
          "relative block h-4 w-7 rounded-full transition-colors",
          on ? "bg-accent" : "bg-active",
        )}
      >
        <span
          className={cn(
            "absolute top-0.5 size-3 rounded-full bg-white transition-[left]",
            on ? "left-3.5" : "left-0.5",
          )}
        />
      </span>
    </button>
  );
}

const defaultHttp: HttpConfig = {
  proxy: { mode: "system", url: "", username: "" },
  timeoutSecs: 20,
  intervalMs: 800,
  userAgent: "",
};

function ScraperDialog({
  kinds,
  initial,
  onClose,
  onSaved,
}: {
  kinds: ScraperKind[];
  initial: ScraperRow;
  onClose: () => void;
  onSaved: () => void;
}) {
  const info = kinds.find((k) => k.kind === initial.kind);
  const [settings, setSettings] = useState<Record<string, unknown>>({
    ...info?.defaults,
    ...initial.settings,
  });
  const [http, setHttp] = useState<HttpConfig>({
    ...defaultHttp,
    ...initial.http,
    proxy: { ...defaultHttp.proxy, ...initial.http.proxy },
  });
  // undefined = 不修改密码
  const [password, setPassword] = useState<string | undefined>(undefined);
  // 密钥类设置：只发送用户这次填写的
  const [secrets, setSecrets] = useState<Record<string, string>>({});
  const missingSecret = (info?.fields ?? []).some(
    (f) => f.type === "secret" && !secrets[f.key]?.trim() && !initial.secretsSet?.[f.key],
  );
  const [busy, setBusy] = useState(false);
  const [chromeBusy, setChromeBusy] = useState(false);
  const [bridge, setBridge] = useState<{
    session: number;
    port: number;
    domain: string;
    extensionDir: string;
  } | null>(null);

  const importChromeCookie = async () => {
    setChromeBusy(true);
    try {
      const r = await rpc<{ session: number; port: number; domain: string; extensionDir: string }>(
        "scrapers.chromeCookiesBridgeStart",
        { url: String(settings.baseUrl ?? ""), kind: initial.kind },
      );
      setBridge(r);
    } catch (e) {
      toast.error((e as Error).message);
      setChromeBusy(false);
    }
  };

  useEffect(() => {
    if (!bridge) return;
    let cancelled = false;
    const poll = async () => {
      try {
        const r = await rpc<{
          session: number;
          status: string;
          cookie?: string;
          count?: number;
          domain?: string;
          userAgent?: string;
          message?: string;
        }>("scrapers.chromeCookiesBridgePoll");
        if (cancelled || r.session !== bridge.session) return;
        if (r.status === "ok" && r.cookie) {
          const cookie = r.cookie;
          setSettings((prev) => ({ ...prev, cookie }));
          if (r.userAgent) setHttp((prev) => ({ ...prev, userAgent: r.userAgent! }));
          toast.success(`已从 Chrome 读取 ${r.count ?? 0} 条 Cookie`, {
            description: `域名：${r.domain ?? bridge.domain}。保存后生效。`,
          });
          setBridge(null);
          setChromeBusy(false);
        } else if (r.status === "timeout" || r.status === "error") {
          toast.error(r.message || (r.status === "timeout" ? "等待 Chrome 扩展发送超时，请重试" : "读取 Cookie 失败"));
          setBridge(null);
          setChromeBusy(false);
        }
      } catch {
        /* 单次轮询失败忽略，下次继续 */
      }
    };
    const timer = setInterval(poll, 700);
    return () => {
      cancelled = true;
      clearInterval(timer);
    };
  }, [bridge]);

  const save = async () => {
    setBusy(true);
    try {
      const body = {
        settings,
        http: { ...http, userAgent: http.userAgent || undefined },
        secrets,
        password,
      };
      await rpc("scrapers.update", { id: initial.id, ...body });
      toast("已保存");
      onSaved();
    } catch (e) {
      toast.error((e as Error).message);
    } finally {
      setBusy(false);
    }
  };

  return (
    <Dialog
      open
      onOpenChange={(o) => !o && onClose()}
      title={`修改刮削器：${initial.name}`}
      description={info?.description}
      width={600}
      footer={
        <>
          <Button variant="ghost" onClick={onClose}>
            取消
          </Button>
          <Button variant="primary" disabled={busy || missingSecret} onClick={save}>
            保存
          </Button>
        </>
      }
    >
      <div className="flex max-h-[60vh] flex-col gap-5 pb-1">
        {info && info.fields.length > 0 && (
          <Group title={`${info.name} 设置`}>
            {info.fields.map((f) => (
              <Field key={f.key} label={f.label} hint={f.hint}>
                {f.type === "secret" ? (
                  <Input
                    type="password"
                    autoComplete="off"
                    value={secrets[f.key] ?? ""}
                    onChange={(e) => setSecrets({ ...secrets, [f.key]: e.target.value })}
                    placeholder={initial.secretsSet?.[f.key] ? "已设置，留空不修改" : "必填"}
                    invalid={missingSecret}
                  />
                ) : f.type === "select" ? (
                  <select
                    value={String(settings[f.key] ?? "")}
                    onChange={(e) => setSettings({ ...settings, [f.key]: e.target.value })}
                    className="h-8 rounded-md border border-border-subtle bg-sunken px-2 text-body text-primary outline-none focus:border-accent"
                  >
                    {f.options.map(([v, l]) => (
                      <option key={v} value={v}>
                        {l}
                      </option>
                    ))}
                  </select>
                ) : f.key === "cookie" ? (
                  <div className="flex flex-col gap-2">
                    <div className="flex items-center gap-2">
                      <div className="min-w-0 flex-1">
                        <Input
                          value={String(settings[f.key] ?? "")}
                          onChange={(e) => setSettings({ ...settings, [f.key]: e.target.value })}
                        />
                      </div>
                      <Button
                        size="sm"
                        variant="ghost"
                        icon={chromeBusy ? <Spinner className="size-3.5" /> : <Cookie />}
                        disabled={chromeBusy}
                        onClick={importChromeCookie}
                      >
                        {chromeBusy ? "等待 Chrome…" : "从 Chrome 读取"}
                      </Button>
                    </div>
                    {bridge && (
                      <div className="flex flex-col gap-1.5 rounded-md border border-border-subtle bg-raised px-3 py-2 text-caption text-secondary">
                        <div className="text-primary">等待 Chrome 扩展发送 {bridge.domain} 的 Cookie…</div>
                        <div className="text-micro text-tertiary">
                          首次使用需加载一次扩展：Chrome 地址栏打开 <span className="text-primary">chrome://extensions</span>
                          ，开启「开发者模式」，点击「加载已解压的扩展程序」，选择下方目录：
                        </div>
                        <div className="flex items-center gap-2">
                          <span className="min-w-0 flex-1 break-all text-micro text-secondary select-all">{bridge.extensionDir}</span>
                          <Button
                            size="sm"
                            variant="ghost"
                            onClick={() => rpc("scrapers.openChromeExtensionDir").catch((e) => toast.error((e as Error).message))}
                          >
                            打开扩展目录
                          </Button>
                        </div>
                        <div className="text-micro text-tertiary">
                          加载后点击 Chrome 工具栏的「Cinebox Cookie 桥接」图标，弹窗会自动发送 Cookie（Chrome 不用关闭）。之后每次只需要点一下扩展图标。
                        </div>
                        <div>
                          <Button
                            size="sm"
                            variant="ghost"
                            onClick={() => {
                              setBridge(null);
                              setChromeBusy(false);
                            }}
                          >
                            取消
                          </Button>
                        </div>
                      </div>
                    )}
                  </div>
                ) : (
                  <Input
                    value={String(settings[f.key] ?? "")}
                    onChange={(e) =>
                      setSettings({
                        ...settings,
                        [f.key]: f.type === "number" ? Number(e.target.value) || 0 : e.target.value,
                      })
                    }
                  />
                )}
              </Field>
            ))}
          </Group>
        )}

        <Group title="网络">
          <Field label="代理">
            <Segmented
              value={http.proxy.mode}
              onValueChange={(mode) => setHttp({ ...http, proxy: { ...http.proxy, mode } })}
              options={[
                { value: "system", label: "系统代理" },
                { value: "none", label: "直连" },
                { value: "custom", label: "指定代理" },
              ]}
            />
          </Field>
          {http.proxy.mode === "custom" && (
            <>
              <Field label="代理地址" hint="支持 http://、https://、socks5://，例如 socks5://127.0.0.1:1080">
                <Input
                  value={http.proxy.url}
                  onChange={(e) => setHttp({ ...http, proxy: { ...http.proxy, url: e.target.value } })}
                  placeholder="http://127.0.0.1:7890"
                />
              </Field>
              <div className="grid grid-cols-2 gap-3">
                <Field label="用户名（可选）">
                  <Input
                    value={http.proxy.username}
                    onChange={(e) => setHttp({ ...http, proxy: { ...http.proxy, username: e.target.value } })}
                  />
                </Field>
                <Field label="密码（可选）" hint="保存在 Windows 凭据管理器，不写入数据库">
                  <Input
                    type="password"
                    value={password ?? ""}
                    onChange={(e) => setPassword(e.target.value)}
                    placeholder={initial.hasPassword ? "已设置，留空不修改" : ""}
                  />
                </Field>
              </div>
            </>
          )}
          <div className="grid grid-cols-2 gap-3">
            <Field label="超时（秒）">
              <Input
                value={String(http.timeoutSecs)}
                onChange={(e) => setHttp({ ...http, timeoutSecs: Number(e.target.value) || 20 })}
              />
            </Field>
            <Field label="请求间隔（毫秒）" hint="避免请求太快被限流">
              <Input
                value={String(http.intervalMs)}
                onChange={(e) => setHttp({ ...http, intervalMs: Number(e.target.value) || 0 })}
              />
            </Field>
          </div>
        </Group>
      </div>
    </Dialog>
  );
}

function Group({ title, children }: { title: string; children: ReactNode }) {
  return (
    <div className="flex flex-col gap-3">
      <div className="text-caption font-semibold text-secondary">{title}</div>
      {children}
    </div>
  );
}

function Field({ label, hint, children }: { label: string; hint?: string; children: ReactNode }) {
  return (
    <div className="flex flex-col gap-1.5">
      <span className="text-caption text-secondary">{label}</span>
      {children}
      {hint && <span className="text-micro text-tertiary">{hint}</span>}
    </div>
  );
}
