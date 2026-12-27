// Glasslet components. Documentation only: the bundle renders static markup with bundle.css classes.
export type TintName = 'autumn' | 'forest' | 'azalea' | 'amethyst' | 'ocean' | 'grey';
export type IconName = 'menu' | 'calc' | 'unit' | 'currency' | 'radix' | 'formula' | 'history' | 'settings' | 'help' | 'search' | 'download' | 'upload' | 'delete' | 'close' | 'back' | 'swap' | 'expand' | 'star' | 'star-border' | 'font' | 'person' | 'gavel' | 'code' | 'email' | 'article' | 'keyboard' | 'eye' | 'book' | 'check' | 'edit' | 'copy' | 'pin' | 'fullscreen' | 'fullscreen-exit' | 'maximize' | 'restore' | 'minimize' | 'cloud' | 'refresh' | 'up' | 'down' | 'undo' | 'dropdown' | 'info' | 'list' | 'loop' | 'palette' | 'opacity' | 'chip' | 'op-add' | 'op-sub' | 'op-mul' | 'op-div' | 'op-mod' | 'op-pow' | 'op-root' | 'op-shr' | 'op-shl' | 'op-and' | 'op-or' | 'op-xor' | 'op-nand' | 'op-nor' | 'op-xnor' | 'arrow-up' | 'add' | 'remove' | 'chevron-left' | 'chevron-right' | 'tips' | 'edit-note' | 'more-vert' | 'format-size' | 'replay' | 'publish' | 'glass-bar' | 'backspace' | 'shift' | 'eye-off' | 'lock' | 'shift-lock';
export interface GlassPanelProps { tint?: TintName; fullscreen?: boolean; children?: string }
export interface TitleBarProps { title: string; tint?: TintName; buttons?: string }
export interface WindowButtonProps { icon: IconName; lit?: boolean; danger?: boolean; label: string }
export interface HeadButtonProps { text?: string; icon?: IconName; lit?: boolean; touch?: boolean }
export interface BarButtonProps { icon: IconName; lit?: boolean; label: string }
export interface IconButtonProps { icon: IconName; active?: boolean; enabled?: boolean; label: string }
export interface SmallButtonProps { text: string; icon?: IconName }
export interface SearchFieldProps { placeholder: string; value?: string; focused?: boolean }
export interface PickerProps { items: { id: string; label: string; detail?: string; fav?: number }[]; current?: string; highlight?: number }
export interface SwatchProps { tint: TintName; current?: boolean }
export interface ColourBarProps { tint: TintName; alpha: number; noAlpha?: boolean }
export interface SwitchProps { on: boolean; label: string }
export interface ChipProps { text: string; on?: boolean; enabled?: boolean }
export interface PopupMenuProps { items: { id: string; text: string; caption?: string; key?: string; icon?: IconName; danger?: boolean }[]; highlight?: number; touch?: boolean }
export interface ConfirmDialogProps { question: string; yes: string; no: string; danger?: boolean; defaultYes?: boolean }
export interface ModalDialogProps { title: string; width?: number; height?: number; children?: string }
export interface TipsDialogProps { tips: string[]; index: number; onStart: boolean }
export interface KeyTooltipProps { text: string; kind: 0 | 1 }
export interface ToastStackProps { toasts: { text: string; kind: 0 | 1 | 2; action?: string }[] }
export interface MiniMonthProps { year: number; month: number; picked?: string; today?: string; busy?: boolean[] }
export interface GlassTileProps { on?: boolean; fill?: number; add?: boolean; children?: string }
export interface ClockFaceProps { time: string; seconds?: boolean }
export interface FlipClockProps { time: string; seconds?: string; half?: string; size?: number; wide?: number }
export interface LcdDisplayProps { text: string; seconds?: string; size?: number }
export interface TimeKeypadProps { value: string }
export interface SettingsPageProps { sections: { title: string; rows: { label: string; note?: string; kind: "switch" | "choice" | "step" | "button" }[] }[] }
export interface KeyFocusProps { radius?: number; arrows?: boolean }
export interface ScrollHintProps { live?: boolean; hot?: boolean }
export interface IconProps { name: IconName; size?: number }
export declare function icon(name: IconName, size?: number): string;
export declare function hydrate(root?: ParentNode): void;
