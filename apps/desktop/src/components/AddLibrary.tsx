import { Button, Dialog, IconButton, Input, Segmented, toast } from "@cinebox/ui";
import { useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "@tanstack/react-router";
import { FolderOpen, FolderPlus, Network, Plus, X } from "lucide-react";
import { useState } from "react";
import { create } from "zustand";
import { pickFolders, rpc } from "../api/client";
import { qk } from "../api/hooks";
import { isTauri } from "../lib/platform";
import { RemoteShareForm } from "./RemoteShares";

export type AddLibraryMode = "local" | "network";

/** 全局"添加媒体库"对话框的开关，侧栏、欢迎页、拖放都能打开它 */
export const useAddLibrary = create<{
  open: boolean;
  folders: string[];
  mode: AddLibraryMode;
  show: (folders?: string[], mode?: AddLibraryMode) => void;
  hide: () => void;
}>((set) => ({
  open: false,
  folders: [],
  mode: "local",
  show: (folders = [], mode = "local") => set({ open: true, folders, mode }),
  hide: () => set({ open: false, folders: [], mode: "local" }),
}));

export function AddLibraryButton({ size = "lg" as "lg" | "md" }) {
  const show = useAddLibrary((s) => s.show);
  return (
    <Button variant="primary" size={size} icon={<FolderPlus />} onClick={() => show()}>
      添加媒体库
    </Button>
  );
}

export function AddLibraryDialog() {
  const { open, folders: initial, mode, hide } = useAddLibrary();
  return open ? <AddLibraryForm initial={initial} initialMode={mode} onClose={hide} /> : null;
}

function AddLibraryForm({
  initial,
  initialMode,
  onClose,
}: {
  initial: string[];
  initialMode: AddLibraryMode;
  onClose: () => void;
}) {
  const qc = useQueryClient();
  const navigate = useNavigate();
  const [mode, setMode] = useState<AddLibraryMode>(initialMode);
  const [name, setName] = useState("");
  const [folders, setFolders] = useState<string[]>(initial.length ? initial : [""]);
  const [busy, setBusy] = useState(false);

  const browse = async (i: number) => {
    const picked = await pickFolders();
    if (!picked?.length) return;
    setFolders((f) => {
      const next = [...f];
      next.splice(i, 1, ...picked);
      return next;
    });
  };

  const valid = folders.some((f) => f.trim());
  const submit = async () => {
    setBusy(true);
    try {
      const { id } = await rpc<{ id: number }>("libraries.create", {
        name,
        folders: folders.filter((f) => f.trim()),
      });
      await qc.invalidateQueries({ queryKey: qk.libraries });
      toast("已添加媒体库，正在扫描", { description: "扫描到的影片会实时出现。" });
      onClose();
      navigate({ to: "/movies", search: { lib: id } });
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
      title={mode === "network" ? "添加网络共享" : "添加媒体库"}
      description={
        mode === "network"
          ? "连接 NAS 或局域网共享。Cinebox 会把它挂载为本地盘符，然后作为媒体库扫描和播放。"
          : "选择一个或多个存放电影的文件夹。Cinebox 只读取文件，不会修改或移动它们。"
      }
      width={560}
      footer={
        mode === "local" ? (
          <>
            <Button variant="ghost" onClick={onClose}>
              取消
            </Button>
            <Button variant="primary" disabled={!valid || busy} onClick={submit}>
              {busy ? "正在添加…" : "添加并扫描"}
            </Button>
          </>
        ) : undefined
      }
    >
      <div className="flex flex-col gap-4">
        <Segmented<AddLibraryMode>
          value={mode}
          onValueChange={setMode}
          options={[
            { value: "local", label: "本地 / 网络路径", icon: <FolderOpen /> },
            { value: "network", label: "SMB / WebDAV", icon: <Network /> },
          ]}
        />
        {mode === "network" ? (
          <RemoteShareForm
            forceAddLibrary
            addLibraryByDefault
            submitLabel="连接并添加媒体库"
            onLibraryCreated={(id) => {
              onClose();
              navigate({ to: "/movies", search: { lib: id } });
            }}
            onDone={onClose}
          />
        ) : (
          <>
            <label className="flex flex-col gap-1.5">
              <span className="text-caption text-secondary">名称（可选，默认使用文件夹名）</span>
              <Input value={name} onChange={(e) => setName(e.target.value)} placeholder="例如：本地电影" />
            </label>
            <div className="flex flex-col gap-1.5">
              <span className="text-caption text-secondary">文件夹</span>
              {folders.map((f, i) => (
                <div
                  // biome-ignore lint/suspicious/noArrayIndexKey: 行按位置编辑
                  key={i}
                  className="flex items-center gap-2"
                >
                  <Input
                    className="flex-1"
                    prefix={<FolderOpen />}
                    value={f}
                    onChange={(e) => setFolders((x) => x.map((v, j) => (j === i ? e.target.value : v)))}
                    placeholder={
                      isTauri
                        ? "点击右侧按钮选择，或粘贴路径（含 \\\\NAS\\共享名）"
                        : "粘贴文件夹路径，例如 D:\\Cinebox\\testdata\\showcase"
                    }
                    onKeyDown={(e) => e.key === "Enter" && valid && submit()}
                  />
                  {isTauri && (
                    <Button variant="outline" onClick={() => browse(i)}>
                      选择…
                    </Button>
                  )}
                  {folders.length > 1 && (
                    <IconButton
                      label="移除"
                      size="sm"
                      onClick={() => setFolders((x) => x.filter((_, j) => j !== i))}
                    >
                      <X />
                    </IconButton>
                  )}
                </div>
              ))}
              <button
                type="button"
                onClick={() => setFolders((x) => [...x, ""])}
                className="mt-1 inline-flex w-fit items-center gap-1.5 rounded-md px-1.5 py-1 text-caption text-secondary hover:bg-hover hover:text-primary"
              >
                <Plus className="size-3.5" /> 再添加一个文件夹
              </button>
            </div>
            {isTauri && (
              <div className="text-caption text-tertiary">
                需要账号密码的 SMB 或 WebDAV 共享，请切换到「SMB / WebDAV」自动挂载。
              </div>
            )}
          </>
        )}
      </div>
    </Dialog>
  );
}
