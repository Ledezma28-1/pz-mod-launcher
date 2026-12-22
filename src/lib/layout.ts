const PANEL_MIN = 1060;

export const isNarrow = (width: number, zoom: number): boolean => width / zoom < PANEL_MIN;
