import type { Meta, StoryObj } from "@storybook/react-vite";
import {
  Check,
  Copy,
  Eye,
  FolderOpen,
  Heart,
  LayoutGrid,
  List,
  MoreHorizontal,
  Pencil,
  Play,
  Rows3,
  Tag,
  Trash2,
} from "lucide-react";
import { useState } from "react";
import { Button, IconButton } from "../components/button";
import { Chip } from "../components/chip";
import { ConfirmDialog, Dialog } from "../components/dialog";
import { ProgressBar, Skeleton, Spinner } from "../components/feedback";
import { Input, SearchField } from "../components/input";
import { Kbd } from "../components/kbd";
import { ContextMenu, DropdownMenu, type MenuEntry } from "../components/menu";
import { Segmented } from "../components/segmented";
import { Slider } from "../components/slider";
import { Toaster, toast } from "../components/toast";
import { Tooltip } from "../components/tooltip";

const meta: Meta = { title: "基础组件/总览" };
export default meta;

function Section({ title, children }: { title: string; children: React.ReactNode }) {
  return (
    <section className="flex flex-col gap-3">
      <h3 className="text-caption font-semibold tracking-wide text-tertiary uppercase">{title}</h3>
      <div className="flex flex-wrap items-center gap-3">{children}</div>
    </section>
  );
}

const menuItems: MenuEntry[] = [
  { id: "play", label: "播放", icon: <Play />, shortcut: "Ctrl Enter" },
  { id: "open", label: "打开所在文件夹", icon: <FolderOpen /> },
  { id: "s1", type: "separator" },
  { id: "played", label: "标记为看过", icon: <Eye />, shortcut: "W" },
  { id: "fav", label: "收藏", icon: <Heart />, shortcut: "F" },
  {
    id: "tag",
    type: "submenu",
    label: "添加标签",
    icon: <Tag />,
    items: [
      { id: "t1", label: "周末片单" },
      { id: "t2", label: "经典默片" },
    ],
  },
  { id: "edit", label: "编辑", icon: <Pencil />, shortcut: "E" },
  { id: "copy", label: "复制标题", icon: <Copy /> },
  { id: "s2", type: "separator" },
  { id: "remove", label: "从库中移除", icon: <Trash2 />, danger: true },
];

export const Overview: StoryObj = {
  name: "总览",
  render: () => {
    const [q, setQ] = useState("");
    const [view, setView] = useState<"grid" | "list" | "banner">("grid");
    const [size, setSize] = useState(60);
    const [open, setOpen] = useState(false);
    const [confirm, setConfirm] = useState(false);
    const [chips, setChips] = useState(["科幻", "2010–2024", "评分 ≥ 8", "未看过"]);
    return (
      <div className="flex max-w-3xl flex-col gap-8">
        <Toaster />
        <Section title="按钮">
          <Button variant="primary" icon={<Play className="fill-current" />} size="lg">
            播放
          </Button>
          <Button icon={<Check />}>看过</Button>
          <Button variant="outline">编辑</Button>
          <Button variant="ghost">取消</Button>
          <Button variant="danger" icon={<Trash2 />}>
            删除
          </Button>
          <Button disabled>禁用</Button>
          <Tooltip content="收藏" shortcut="F">
            <IconButton label="收藏">
              <Heart />
            </IconButton>
          </Tooltip>
          <DropdownMenu
            trigger={
              <IconButton label="更多" variant="secondary">
                <MoreHorizontal />
              </IconButton>
            }
            items={menuItems}
          />
        </Section>

        <Section title="叠在图片上的按钮">
          <div
            className="flex h-28 w-full items-end gap-2 rounded-lg bg-cover bg-center p-4"
            style={{
              backgroundImage: "url(/testdata/showcase/Metropolis%20(1927)/fanart.jpg)",
              backgroundColor: "#3a3f4b",
            }}
          >
            <Button variant="primary" icon={<Play className="fill-current" />}>
              播放
            </Button>
            <Button variant="glass" icon={<Check />}>
              看过
            </Button>
            <IconButton variant="glass" label="收藏">
              <Heart />
            </IconButton>
          </div>
        </Section>

        <Section title="输入">
          <div className="w-80">
            <SearchField
              value={q}
              onValueChange={setQ}
              placeholder="搜索影片、演员、标签…"
              shortcut="Ctrl K"
            />
          </div>
          <div className="w-60">
            <Input placeholder="片名" />
          </div>
          <div className="w-60">
            <Input placeholder="无效输入" invalid defaultValue="19x9" />
          </div>
        </Section>

        <Section title="分段切换 / 滑杆">
          <Segmented
            iconOnly
            value={view}
            onValueChange={setView}
            options={[
              { value: "grid", label: "海报墙", icon: <LayoutGrid /> },
              { value: "list", label: "列表", icon: <List /> },
              { value: "banner", label: "横幅", icon: <Rows3 /> },
            ]}
          />
          <Segmented
            value={view}
            onValueChange={setView}
            options={[
              { value: "grid", label: "海报墙" },
              { value: "list", label: "列表" },
              { value: "banner", label: "横幅" },
            ]}
          />
          <Slider label="卡片大小" value={size} onValueChange={setSize} />
        </Section>

        <Section title="胶囊（已生效的筛选条件）">
          {chips.map((c) => (
            <Chip key={c} onRemove={() => setChips((x) => x.filter((y) => y !== c))}>
              {c}
            </Chip>
          ))}
          <Chip tone="accent">科幻</Chip>
          <Chip tone="outline">剧情</Chip>
          <Chip color="#3fb97a">周末片单</Chip>
        </Section>

        <Section title="快捷键">
          <Kbd>Ctrl K</Kbd>
          <Kbd>Alt ←</Kbd>
          <Kbd>W</Kbd>
        </Section>

        <Section title="加载与进度">
          <Spinner />
          <div className="w-48">
            <ProgressBar value={0.62} />
          </div>
          <Skeleton className="h-24 w-16" />
          <Skeleton className="h-4 w-40" />
        </Section>

        <Section title="弹出层">
          <Button onClick={() => setOpen(true)}>打开对话框</Button>
          <Button onClick={() => setConfirm(true)}>危险确认</Button>
          <Button
            onClick={() =>
              toast("已标记为看过", { action: { label: "撤销", onClick: () => toast("已撤销") } })
            }
          >
            Toast
          </Button>
          <ContextMenu items={menuItems}>
            <div className="flex h-16 w-48 items-center justify-center rounded-md border border-dashed border-border-strong text-caption text-tertiary">
              在此处右键
            </div>
          </ContextMenu>
        </Section>

        <Dialog
          open={open}
          onOpenChange={setOpen}
          title="添加媒体库"
          description="选择一个或多个包含电影的文件夹。"
          footer={
            <>
              <Button variant="ghost" onClick={() => setOpen(false)}>
                取消
              </Button>
              <Button variant="primary" onClick={() => setOpen(false)}>
                添加并扫描
              </Button>
            </>
          }
        >
          <div className="flex flex-col gap-3">
            <Input placeholder="媒体库名称" defaultValue="本地电影" />
            <Input prefix={<FolderOpen />} placeholder="E:\电影" />
          </div>
        </Dialog>
        <ConfirmDialog
          open={confirm}
          onOpenChange={setConfirm}
          title="从库中移除 3 部影片？"
          description="只移除元数据，硬盘上的视频文件不会被删除。"
          confirmLabel="移除"
          danger
          onConfirm={() => toast("已移除 3 部影片")}
        />
      </div>
    );
  },
};
