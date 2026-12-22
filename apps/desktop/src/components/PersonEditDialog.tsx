import { Button, CardFallback, Dialog, Input } from "@cinebox/ui";
import { useQueryClient } from "@tanstack/react-query";
import { ImagePlus } from "lucide-react";
import { type ReactNode, useState } from "react";
import { imageUrl, pickImage, rpc } from "../api/client";
import type { PersonDetail } from "../api/types";
import { withUndo } from "../api/undo";
import { isTauri } from "../lib/platform";

/** 编辑人物：姓名、原名、生卒、出生地、简介、头像。保存可撤销。 */
export function PersonEditDialog({ person: p, onClose }: { person: PersonDetail; onClose: () => void }) {
  const qc = useQueryClient();
  const init = {
    name: p.name,
    originalName: p.originalName ?? "",
    birthDate: p.birthDate ?? "",
    deathDate: p.deathDate ?? "",
    birthPlace: p.birthPlace ?? "",
    biography: p.biography ?? "",
  };
  const [d, setD] = useState(init);
  const set = (k: keyof typeof init, v: string) => setD((x) => ({ ...x, [k]: v }));
  const patch = Object.fromEntries(Object.entries(d).filter(([k, v]) => init[k as keyof typeof init] !== v));
  const changed = Object.keys(patch).length > 0;

  const save = async () => {
    await withUndo(qc, `已保存“${d.name.trim()}”`, () => rpc("people.update", { id: p.id, patch }));
    onClose();
  };
  const changePhoto = async () => {
    const path = isTauri ? await pickImage("选择头像") : window.prompt("图片文件的完整路径");
    if (!path) return;
    await withUndo(qc, "已更换头像", () =>
      rpc("artworks.add", { owner: { kind: "person", id: p.id }, type: "profile", path, primary: true }),
    );
  };

  return (
    <Dialog
      open
      onOpenChange={(o) => !o && onClose()}
      title="编辑人物"
      width={600}
      footer={
        <>
          <Button variant="ghost" onClick={onClose}>
            取消
          </Button>
          <Button variant="primary" disabled={!changed || !d.name.trim()} onClick={save}>
            保存
          </Button>
        </>
      }
    >
      <div className="flex gap-5 pb-1">
        <div className="flex shrink-0 flex-col items-center gap-2">
          <div className="relative size-24 overflow-hidden rounded-full bg-raised ring-1 ring-border-subtle">
            {p.photo ? (
              <img src={imageUrl(p.photo.id, 200)} alt={p.name} className="size-full object-cover" />
            ) : (
              <CardFallback title={p.name} variant="initials" />
            )}
          </div>
          <Button size="sm" variant="ghost" icon={<ImagePlus />} onClick={changePhoto}>
            更换头像
          </Button>
        </div>
        <div className="grid flex-1 grid-cols-2 gap-x-4 gap-y-3">
          <Field label="姓名">
            <Input value={d.name} onChange={(e) => set("name", e.target.value)} invalid={!d.name.trim()} />
          </Field>
          <Field label="原名">
            <Input value={d.originalName} onChange={(e) => set("originalName", e.target.value)} />
          </Field>
          <Field label="出生日期">
            <Input
              value={d.birthDate}
              onChange={(e) => set("birthDate", e.target.value)}
              placeholder="1895-10-04"
            />
          </Field>
          <Field label="逝世日期">
            <Input value={d.deathDate} onChange={(e) => set("deathDate", e.target.value)} />
          </Field>
          <Field label="出生地" wide>
            <Input value={d.birthPlace} onChange={(e) => set("birthPlace", e.target.value)} />
          </Field>
          <Field label="简介" wide>
            <textarea
              value={d.biography}
              onChange={(e) => set("biography", e.target.value)}
              rows={5}
              className="w-full resize-y rounded-md border border-border-subtle bg-sunken px-2.5 py-2 text-body leading-6 outline-none focus:border-accent"
            />
          </Field>
        </div>
      </div>
    </Dialog>
  );
}

function Field({ label, wide, children }: { label: string; wide?: boolean; children: ReactNode }) {
  return (
    <div className={wide ? "col-span-2 flex flex-col gap-1.5" : "flex flex-col gap-1.5"}>
      <span className="text-caption text-secondary">{label}</span>
      {children}
    </div>
  );
}
