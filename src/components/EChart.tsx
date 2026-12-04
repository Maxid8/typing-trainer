// Minimal ECharts wrapper: one chart per div, resized with its container.

import { useEffect, useRef } from "react";
import * as echarts from "echarts/core";
import { BarChart, LineChart } from "echarts/charts";
import { GridComponent, TooltipComponent, DataZoomComponent } from "echarts/components";
import { SVGRenderer } from "echarts/renderers";

echarts.use([BarChart, LineChart, GridComponent, TooltipComponent, DataZoomComponent, SVGRenderer]);

export type ChartOption = echarts.EChartsCoreOption;

/** Colours from the dataviz reference palette, dark steps, checked against --panel. */
export const VIZ = {
  series: "#338ced",
  text: "#c9ced8",
  muted: "#7d8494",
  grid: "#2a2e37",
  axis: "#474b55",
  surface: "#1c1f26",
};

/** Shared axis, grid and tooltip styling, so every chart reads as one system. */
export function baseOption(): ChartOption {
  const axisCommon = {
    axisLine: { lineStyle: { color: VIZ.axis } },
    axisTick: { show: false },
    axisLabel: { color: VIZ.muted, fontSize: 11 },
    splitLine: { lineStyle: { color: VIZ.grid, width: 1 } },
    nameTextStyle: { color: VIZ.muted, fontSize: 11 },
  };
  return {
    animation: false,
    textStyle: { fontFamily: "Segoe UI Variable, Segoe UI, system-ui, sans-serif" },
    grid: { left: 48, right: 16, top: 16, bottom: 36 },
    tooltip: {
      backgroundColor: "#262a33",
      borderColor: "#353a45",
      textStyle: { color: VIZ.text, fontSize: 12 },
    },
    xAxis: { ...axisCommon, splitLine: { show: false } },
    yAxis: { ...axisCommon },
  };
}

export function EChart({ option, height = 220, label }: { option: ChartOption; height?: number; label: string }) {
  const ref = useRef<HTMLDivElement>(null);
  const chart = useRef<echarts.ECharts | null>(null);

  useEffect(() => {
    if (!ref.current) return;
    const c = echarts.init(ref.current, null, { renderer: "svg" });
    chart.current = c;
    const ro = new ResizeObserver(() => c.resize());
    ro.observe(ref.current);
    return () => {
      ro.disconnect();
      c.dispose();
      chart.current = null;
    };
  }, []);

  useEffect(() => {
    chart.current?.setOption(option, true);
  }, [option]);

  return <div ref={ref} className="echart" style={{ height }} role="img" aria-label={label} />;
}
