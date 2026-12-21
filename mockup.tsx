import React, { useState, useEffect, useMemo } from 'react';
import {
  Activity,
  MessageSquare,
  CheckSquare,
  Terminal,
  Wifi,
  WifiOff,
  AlertTriangle,
  ShieldCheck,
  Clock,
  Zap,
  RefreshCw,
  X,
  Database,
  CheckCircle2,
  XCircle,
  Info,
  Filter,
  ArrowUpRight,
  Lock,
  Layers,
  AlertOctagon,
  Send,
  RotateCcw,
  FileJson
} from 'lucide-react';

// 初始模拟标的矩阵数据
const INITIAL_TICKERS = [
  {
    symbol: 'NVDA',
    name: 'NVIDIA Corp',
    secType: 'STK/SMART/USD',
    conId: 4815747,
    dailyTrend: true,
    weeklyTrend: true,
    price: 138.42,
    change: '+2.14%',
    signals: {
      '30m': { status: 'hit', count: 2, time: '14:30 ET', difPrev: -0.42, difCur: -0.39, note: '已收盘确认' },
      '1h': { status: 'none', count: 0 },
      '2h': { status: 'pending', count: 0, note: '未完成bar丢弃' },
      '4h': { status: 'none', count: 0 },
      'Day': { status: 'none', count: 0 },
    },
    alertStatus: 'normal',
    lastBarTs: '2026-12-21T14:30:00-05:00'
  },
  {
    symbol: 'AAPL',
    name: 'Apple Inc',
    secType: 'STK/SMART/USD',
    conId: 265598,
    dailyTrend: true,
    weeklyTrend: false,
    price: 251.18,
    change: '+0.63%',
    signals: {
      '30m': { status: 'none', count: 0 },
      '1h': { status: 'hit', count: 1, time: '14:00 ET', difPrev: -0.81, difCur: -0.77, note: '已收盘确认' },
      '2h': { status: 'none', count: 0 },
      '4h': { status: 'trend_off', count: 0, note: '周线趋势不在' },
      'Day': { status: 'trend_off', count: 0, note: '周线趋势不在' },
    },
    alertStatus: 'normal',
    lastBarTs: '2026-12-21T14:00:00-05:00'
  },
  {
    symbol: 'MSFT',
    name: 'Microsoft Corp',
    secType: 'STK/SMART/USD',
    conId: 272093,
    dailyTrend: true,
    weeklyTrend: true,
    price: 442.90,
    change: '+1.02%',
    signals: {
      '30m': { status: 'none', count: 0 },
      '1h': { status: 'none', count: 0 },
      '2h': { status: 'unknown', count: 0, note: '缺口不压缩/不推送' },
      '4h': { status: 'none', count: 0 },
      'Day': { status: 'none', count: 0 },
    },
    alertStatus: 'normal',
    lastBarTs: '2026-12-21T14:00:00-05:00'
  },
  {
    symbol: 'TSLA',
    name: 'Tesla Inc',
    secType: 'STK/SMART/USD',
    conId: 76792991,
    dailyTrend: false,
    weeklyTrend: false,
    price: 418.05,
    change: '-1.85%',
    signals: {
      '30m': { status: 'trend_off', count: 0 },
      '1h': { status: 'trend_off', count: 0 },
      '2h': { status: 'trend_off', count: 0 },
      '4h': { status: 'trend_off', count: 0 },
      'Day': { status: 'trend_off', count: 0 },
    },
    alertStatus: 'normal',
    lastBarTs: '2026-12-21T14:30:00-05:00'
  },
  {
    symbol: 'SPY',
    name: 'SPDR S&P 500 ETF',
    secType: 'STK/SMART/USD',
    conId: 756733,
    dailyTrend: true,
    weeklyTrend: true,
    price: 602.31,
    change: '+0.41%',
    signals: {
      '30m': { status: 'none', count: 0 },
      '1h': { status: 'none', count: 0 },
      '2h': { status: 'none', count: 0 },
      '4h': { status: 'pending', count: 0, note: '未完成bar丢弃' },
      'Day': { status: 'none', count: 0 },
    },
    alertStatus: 'normal',
    lastBarTs: '2026-12-21T14:30:00-05:00'
  },
  {
    symbol: 'QQQ',
    name: 'Invesco QQQ Trust',
    secType: 'STK/SMART/USD',
    conId: 320227571,
    dailyTrend: true,
    weeklyTrend: true,
    price: 526.74,
    change: '+0.78%',
    signals: {
      '30m': { status: 'none', count: 0 },
      '1h': { status: 'none', count: 0 },
      '2h': { status: 'hit', count: 1, time: '12:00 ET', difPrev: -1.12, difCur: -1.04, note: '已收盘确认' },
      '4h': { status: 'none', count: 0 },
      'Day': { status: 'none', count: 0 },
    },
    alertStatus: 'normal',
    lastBarTs: '2026-12-21T12:00:00-05:00'
  },
  {
    symbol: 'BABA',
    name: 'Alibaba Group',
    secType: 'STK/多交易所歧义',
    conId: null,
    dailyTrend: null,
    weeklyTrend: null,
    price: null,
    change: '--',
    signals: {
      '30m': { status: 'skip' },
      '1h': { status: 'skip' },
      '2h': { status: 'skip' },
      '4h': { status: 'skip' },
      'Day': { status: 'skip' },
    },
    alertStatus: 'ambiguous',
    errorMsg: '合约歧义 (NYSE/SEHK/SMART) · 不默认第一个，已跳过告警'
  },
  {
    symbol: 'SOUN',
    name: 'SoundHound AI',
    secType: 'STK/SMART/USD',
    conId: 55102931,
    dailyTrend: null,
    weeklyTrend: null,
    price: null,
    change: '--',
    signals: {
      '30m': { status: 'no_perm' },
      '1h': { status: 'no_perm' },
      '2h': { status: 'no_perm' },
      '4h': { status: 'no_perm' },
      'Day': { status: 'no_perm' },
    },
    alertStatus: 'no_perm',
    errorMsg: '10089 无行情权限 · 跳过不填 0'
  }
];

const INITIAL_DISCORD_MESSAGES = [
  {
    id: 'msg-1',
    ticker: 'NVDA',
    timeframe: '30m',
    signalTime: '2026-12-21 14:30 ET',
    trendRef: '日线趋势在 (5ATR 高低点抬高)',
    count: 2,
    dedupKey: 'NVDA|30m|1766345400',
    status: 'delivered',
    difChange: '|DIF|: 0.42 → 0.39 (缩小 7.1% ≥ 1%)',
    sentAt: '14:31:04 ET'
  },
  {
    id: 'msg-2',
    ticker: 'AAPL',
    timeframe: '1h',
    signalTime: '2026-12-21 14:00 ET',
    trendRef: '日线趋势在 (5ATR 高低点抬高)',
    count: 1,
    dedupKey: 'AAPL|1h|1766343600',
    status: 'delivered',
    difChange: '|DIF|: 0.81 → 0.77 (缩小 4.9% ≥ 1%)',
    sentAt: '14:01:02 ET'
  },
  {
    id: 'msg-3',
    ticker: 'QQQ',
    timeframe: '2h',
    signalTime: '2026-12-21 12:00 ET',
    trendRef: '日线趋势在 (5ATR 高低点抬高)',
    count: 1,
    dedupKey: 'QQQ|2h|1766336400',
    status: 'delivered',
    difChange: '|DIF|: 1.12 → 1.04 (缩小 7.1% ≥ 1%)',
    sentAt: '12:01:05 ET'
  }
];

const INITIAL_STATE_JSON = [
  { key: 'NVDA|30m|1766345400', ticker: 'NVDA', tf: '30m', pushedAt: '2026-12-21 14:31:04 ET', ttl: '6d 23h' },
  { key: 'AAPL|1h|1766343600', ticker: 'AAPL', tf: '1h', pushedAt: '2026-12-21 14:01:02 ET', ttl: '6d 23h' },
  { key: 'QQQ|2h|1766336400', ticker: 'QQQ', tf: '2h', pushedAt: '2026-12-21 12:01:05 ET', ttl: '6d 21h' }
];

const INITIAL_LOGS = [
  { id: 1, ts: '14:31:04.210', bucket: 'Info', code: '-', msg: 'Discord POST 204 成功，写入 state.json: NVDA|30m|1766345400' },
  { id: 2, ts: '14:31:01.008', bucket: 'Info', code: '2104', msg: 'Market data farm connection is OK:usfarm (信息型，不改状态)' },
  { id: 3, ts: '14:30:59.442', bucket: 'Info', code: '2106', msg: 'HMDS data farm connection is OK:ushmds (信息型，不改状态)' },
  { id: 4, ts: '14:28:12.801', bucket: 'Warn', code: '162', msg: 'Historical Market Data Service error: pacing violation (触发退避重试 15s)' },
  { id: 5, ts: '14:15:03.112', bucket: 'NoData', code: '162', msg: 'HMDS query returned no data: MSFT 2h 窗口缺口 -> 标记 Unknown，不推送' },
  { id: 6, ts: '14:01:02.667', bucket: 'Info', code: '-', msg: 'Discord POST 204 成功，写入 state.json: AAPL|1h|1766343600' },
  { id: 7, ts: '13:45:00.091', bucket: 'Fatal', code: '10089', msg: 'SOUN Requested market data requires additional subscription -> 标「无行情权限」，跳过不填 0' },
  { id: 8, ts: '11:22:18.504', bucket: 'Recoverable', code: '1101', msg: 'Connectivity restored - data lost. 所有行情订阅已触发自动重订阅' },
  { id: 9, ts: '10:05:44.019', bucket: 'Recoverable', code: '1102', msg: 'Connectivity restored - data maintained. 无需重订阅' },
  { id: 10, ts: '09:30:11.300', bucket: 'Warn', code: '-', msg: '合约解析歧义: BABA 返回多个交易所 (NYSE/SEHK/SMART)，已跳过并告警，不默认第一个' },
  { id: 11, ts: '09:30:02.045', bucket: 'NoData', code: '354', msg: 'Requested market data is not subscribed for secondary ticker check' },
  { id: 12, ts: '09:29:55.102', bucket: 'Unknown', code: '9999', msg: '未登记错误码 -> 记日志 + 一次告警，不静默忽略，不当 Fatal' }
];

const INITIAL_PREREQS = [
  { id: 'P-1', title: 'IBKR Pro 账户', status: '未确认', done: false, consequence: 'Lite 不支持 API，根本连不上 Gateway' },
  { id: 'P-2', title: 'IB Gateway 安装 + 版本记录', status: '未确认', done: false, consequence: 'ibapi =6.2.0 的最低 TWS 版本无法核对' },
  { id: 'P-3', title: '行情包订阅 ($14.50/月 或 佣金达标 $4.50/月)', status: '未确认', done: false, consequence: '未订包时 420/10089 全被拒，拿不到任何数据' },
  { id: 'P-4', title: 'TWS API 开关', status: '待检查', done: false, consequence: '需勾 ActiveX and Socket Clients、取消 Read-Only API、核对端口 4002' },
  { id: 'P-5', title: 'Python 导出测试向量 (Rust vs Python 逐根比对)', status: '未做', done: false, consequence: 'Rust 公式无法验证，CD buy 信号不可信' },
  { id: 'P-6', title: 'D-1 / D-2 / D-9 拍板', status: '未定', done: false, consequence: '拉数模块不知道怎么写' },
  { id: 'P-7', title: '历史 K 线 150 根预热实测', status: '待实测', done: false, consequence: 'CD buy 预热不足导致信号算不出或算错' },
  { id: 'P-8', title: 'Discord webhook 地址', status: '未确认', done: false, consequence: '无法推到目标频道' }
];

// 模拟迷你 K 线与 MACD DIF 零轴下首次收敛 SVG 图表
const SignalMiniChart = ({ ticker }) => {
  const isHit = Object.values(ticker.signals).some(s => s.status === 'hit');
  const pricePoints = isHit
    ? [78, 72, 65, 68, 56, 50, 54, 42, 36, 40, 28, 32, 24, 30, 38, 46]
    : [40, 44, 48, 46, 52, 50, 55, 58, 54, 60, 62, 59, 64, 66, 65, 68];

  const difPoints = isHit
    ? [30, 36, 45, 42, 55, 62, 58, 68, 74, 70, 78, 75, 72, 65, 58, 50]
    : [45, 42, 38, 40, 36, 35, 32, 30, 33, 28, 26, 29, 25, 22, 24, 20];

  const toPath = (pts, w = 320, h = 80) =>
    pts.map((y, i) => `${i === 0 ? 'M' : 'L'} ${(i / (pts.length - 1)) * w} ${y}`).join(' ');

  return (
    <div className="space-y-3">
      <div className="bg-[#0B0E14] border border-[#1F2937] rounded-lg p-3">
        <div className="flex items-center justify-between text-[11px] font-mono text-gray-400 mb-2">
          <span>价格走势示意 (已收盘 bar)</span>
          <span className={isHit ? 'text-emerald-400' : 'text-gray-400'}>
            {isHit ? '底背离 + 价格新低' : '无新低'}
          </span>
        </div>
        <svg viewBox="0 0 320 90" className="w-full h-24 overflow-visible">
          <defs>
            <linearGradient id="priceGrad" x1="0" y1="0" x2="0" y2="1">
              <stop offset="0%" stopColor="#10B981" stopOpacity="0.2" />
              <stop offset="100%" stopColor="#10B981" stopOpacity="0" />
            </linearGradient>
          </defs>
          <path d={toPath(pricePoints)} fill="none" stroke="#60A5FA" strokeWidth="2" />
          {isHit && (
            <>
              <circle cx={(12 / 15) * 320} cy={24} r="4" fill="#10B981" />
              <text x={(12 / 15) * 320 - 18} y={15} fill="#10B981" fontSize="10" fontFamily="monospace">CD buy</text>
            </>
          )}
        </svg>
      </div>

      <div className="bg-[#0B0E14] border border-[#1F2937] rounded-lg p-3">
        <div className="flex items-center justify-between text-[11px] font-mono text-gray-400 mb-2">
          <span>MACD DIF (零轴下)</span>
          <span className={isHit ? 'text-emerald-400' : 'text-gray-400'}>
            {isHit ? '首次收敛 |DIF| 缩小 ≥1%' : '运行中'}
          </span>
        </div>
        <svg viewBox="0 0 320 90" className="w-full h-24 overflow-visible">
          <line x1="0" y1="22" x2="320" y2="22" stroke="#374151" strokeDasharray="4 4" strokeWidth="1" />
          <text x="2" y="18" fill="#6B7280" fontSize="9" fontFamily="monospace">0 轴</text>
          <path d={toPath(difPoints)} fill="none" stroke="#A78BFA" strokeWidth="2" />
          {isHit && (
            <>
              <line x1={(10 / 15) * 320} y1={78} x2={(12 / 15) * 320} y2={72} stroke="#10B981" strokeWidth="2.5" />
              <circle cx={(12 / 15) * 320} cy={72} r="4" fill="#10B981" />
              <text x={(10 / 15) * 320 - 10} y={88} fill="#10B981" fontSize="9" fontFamily="monospace">|DIF| 收敛第一根</text>
            </>
          )}
        </svg>
      </div>
    </div>
  );
};

export default function App() {
  const [activeTab, setActiveTab] = useState('monitor');
  const [connState, setConnState] = useState('connected'); // connected | 1101 | 1102 | failed
  const [etTime, setEtTime] = useState('');
  const [tickers, setTickers] = useState(INITIAL_TICKERS);
  const [selectedTicker, setSelectedTicker] = useState(null);
  const [discordMessages, setDiscordMessages] = useState(INITIAL_DISCORD_MESSAGES);
  const [stateRecords, setStateRecords] = useState(INITIAL_STATE_JSON);
  const [logs, setLogs] = useState(INITIAL_LOGS);
  const [logFilter, setLogFilter] = useState('全部');
  const [pacingCount, setPacingCount] = useState(24);
  const [prereqs, setPrereqs] = useState(INITIAL_PREREQS);
  const [decisions, setDecisions] = useState({
    d1: 'B',
    d2: 'A',
    d9: 'MVP'
  });
  const [pendingRetryMsg, setPendingRetryMsg] = useState(null);
  const [toast, setToast] = useState(null);

  // 实时美东时间 (ET) 时钟
  useEffect(() => {
    const updateClock = () => {
      try {
        const now = new Date();
        const formatter = new Intl.DateTimeFormat('en-US', {
          timeZone: 'America/New_York',
          hour12: false,
          year: 'numeric',
          month: '2-digit',
          day: '2-digit',
          hour: '2-digit',
          minute: '2-digit',
          second: '2-digit'
        });
        setEtTime(formatter.format(now) + ' ET');
      } catch {
        setEtTime('2026-12-21 14:35:00 ET');
      }
    };
    updateClock();
    const timer = setInterval(updateClock, 1000);
    return () => clearInterval(timer);
  }, []);

  const showToast = (text, tone = 'emerald') => {
    setToast({ text, tone });
    setTimeout(() => setToast(null), 3200);
  };

  // 切换 Gateway 连接状态
  const cycleConnState = () => {
    const order = ['connected', '1101', '1102', 'failed'];
    const next = order[(order.indexOf(connState) + 1) % order.length];
    setConnState(next);
    const ts = new Date().toTimeString().slice(0, 8) + '.100';
    if (next === '1101') {
      setLogs(prev => [{ id: Date.now(), ts, bucket: 'Recoverable', code: '1101', msg: '模拟触发 1101: 恢复但数据丢失 -> 必须重订阅 + 补当天 K 线' }, ...prev]);
    } else if (next === '1102') {
      setLogs(prev => [{ id: Date.now(), ts, bucket: 'Recoverable', code: '1102', msg: '模拟触发 1102: 恢复且数据保持 -> 无需重订阅' }, ...prev]);
    } else if (next === 'failed') {
      setLogs(prev => [{ id: Date.now(), ts, bucket: 'Fatal', code: 'ERR', msg: '连接失败：请排查 (1) Gateway 未启动 (2) API 未开 (3) 端口非 4002' }, ...prev]);
    } else {
      setLogs(prev => [{ id: Date.now(), ts, bucket: 'Info', code: '2104', msg: 'Gateway 已重新连接 (clientId: 7), usfarm/ushmds OK' }, ...prev]);
    }
  };

  // 模拟盘中信号命中
  const triggerMockSignal = () => {
    const nowSec = Math.floor(Date.now() / 1000);
    const newKey = `SPY|30m|${nowSec}`;
    const newMsg = {
      id: `msg-${Date.now()}`,
      ticker: 'SPY',
      timeframe: '30m',
      signalTime: etTime.slice(0, 16) + ' ET',
      trendRef: '日线趋势在 (5ATR 高低点抬高)',
      count: 1,
      dedupKey: newKey,
      status: 'delivered',
      difChange: '|DIF|: 0.54 → 0.51 (缩小 5.6% ≥ 1%)',
      sentAt: etTime.slice(11, 19) + ' ET'
    };

    setTickers(prev =>
      prev.map(t =>
        t.symbol === 'SPY'
          ? {
              ...t,
              signals: {
                ...t.signals,
                '30m': { status: 'hit', count: 1, time: etTime.slice(11, 16) + ' ET', difPrev: -0.54, difCur: -0.51, note: '已收盘确认' }
              }
            }
          : t
      )
    );
    setDiscordMessages(prev => [newMsg, ...prev]);
    setStateRecords(prev => [{ key: newKey, ticker: 'SPY', tf: '30m', pushedAt: etTime, ttl: '7d 0h' }, ...prev]);
    setPacingCount(prev => Math.min(60, prev + 1));
    setLogs(prev => [
      { id: Date.now(), ts: etTime.slice(11, 19) + '.412', bucket: 'Info', code: '-', msg: `命中 CD buy: SPY 30m -> Discord 推送成功 -> 已写入 state.json (${newKey})` },
      ...prev
    ]);
    showToast('已模拟 SPY 30m CD buy 命中，推送成功后写入 state.json', 'emerald');
  };

  // 模拟推送失败与重试
  const simulateFailedPush = () => {
    const key = `MSFT|1h|${Math.floor(Date.now() / 1000)}`;
    const failMsg = {
      id: `fail-${Date.now()}`,
      ticker: 'MSFT',
      timeframe: '1h',
      signalTime: etTime.slice(0, 16) + ' ET',
      trendRef: '日线趋势在 (5ATR 高低点抬高)',
      count: 1,
      dedupKey: key,
      status: 'failed',
      difChange: '|DIF|: 0.90 → 0.85 (缩小 5.5% ≥ 1%)',
      sentAt: '等待重试'
    };
    setPendingRetryMsg(failMsg);
    setDiscordMessages(prev => [failMsg, ...prev]);
    setLogs(prev => [
      { id: Date.now(), ts: etTime.slice(11, 19) + '.880', bucket: 'Warn', code: 'HTTP', msg: `Discord 推送失败 (网络超时)，未写入 state.json (${key})，等待下次补推` },
      ...prev
    ]);
    showToast('模拟推送失败：state.json 未记录该键，不会真丢信号', 'amber');
  };

  const retryFailedPush = () => {
    if (!pendingRetryMsg) return;
    setDiscordMessages(prev =>
      prev.map(m => (m.id === pendingRetryMsg.id ? { ...m, status: 'delivered', sentAt: etTime.slice(11, 19) + ' ET (补推)' } : m))
    );
    setStateRecords(prev => [{ key: pendingRetryMsg.dedupKey, ticker: pendingRetryMsg.ticker, tf: pendingRetryMsg.timeframe, pushedAt: etTime, ttl: '7d 0h' }, ...prev]);
    setLogs(prev => [
      { id: Date.now(), ts: etTime.slice(11, 19) + '.204', bucket: 'Info', code: '-', msg: `补推成功: ${pendingRetryMsg.dedupKey} 已写入 state.json` },
      ...prev
    ]);
    setPendingRetryMsg(null);
    showToast('补推成功！已安全写入 state.json', 'emerald');
  };

  const filteredLogs = useMemo(() => {
    if (logFilter === '全部') return logs;
    return logs.filter(l => l.bucket === logFilter);
  }, [logs, logFilter]);

  const hitCount = useMemo(() => {
    let count = 0;
    tickers.forEach(t => {
      Object.values(t.signals).forEach(s => {
        if (s.status === 'hit') count += 1;
      });
    });
    return count;
  }, [tickers]);

  const connMeta = {
    connected: { label: '已连接 · 127.0.0.1:4002 (id:7)', color: 'text-emerald-400', dot: 'bg-emerald-400', border: 'border-emerald-500/30 bg-emerald-500/10' },
    '1101': { label: '1101 恢复 · 需重订阅', color: 'text-amber-400', dot: 'bg-amber-400', border: 'border-amber-500/30 bg-amber-500/10' },
    '1102': { label: '1102 恢复 · 数据保持', color: 'text-blue-400', dot: 'bg-blue-400', border: 'border-blue-500/30 bg-blue-500/10' },
    failed: { label: '连接失败 · 检查端口/API', color: 'text-rose-400', dot: 'bg-rose-400', border: 'border-rose-500/30 bg-rose-500/10' }
  }[connState];

  const renderCell = (cell, timeframe) => {
    if (!cell || cell.status === 'none') {
      return <span className="text-gray-600 font-mono text-xs">—</span>;
    }
    if (cell.status === 'hit') {
      return (
        <span className="inline-flex items-center gap-1 px-2 py-0.5 rounded bg-emerald-500/15 border border-emerald-500/40 text-emerald-300 font-mono text-xs font-semibold">
          <Zap className="w-3 h-3" />
          第{cell.count}次
        </span>
      );
    }
    if (cell.status === 'trend_off') {
      return <span className="text-gray-500 font-mono text-[11px]">趋势不在</span>;
    }
    if (cell.status === 'unknown') {
      return (
        <span className="inline-flex items-center gap-1 px-2 py-0.5 rounded bg-amber-500/10 border border-amber-500/30 text-amber-300 font-mono text-[11px]">
          Unknown
        </span>
      );
    }
    if (cell.status === 'pending') {
      return <span className="text-blue-400/80 font-mono text-[11px]">未收盘丢弃</span>;
    }
    if (cell.status === 'skip' || cell.status === 'no_perm') {
      return <span className="text-rose-400/70 font-mono text-[11px]">跳过</span>;
    }
    return <span className="text-gray-600">—</span>;
  };

  return (
    <div className="min-h-screen bg-[#0B0E14] text-gray-200 flex flex-col font-sans selection:bg-emerald-500/30">
      {/* Toast 提示 */}
      {toast && (
        <div className="fixed bottom-5 right-5 z-50 px-4 py-2.5 rounded-lg bg-[#111622] border border-emerald-500/40 shadow-2xl flex items-center gap-2 text-xs font-mono text-emerald-300">
          <CheckCircle2 className="w-4 h-4 shrink-0" />
          {toast.text}
        </div>
      )}

      {/* 顶部全局状态栏 */}
      <header className="sticky top-0 z-30 bg-[#0B0E14]/95 backdrop-blur border-b border-[#1F2937] px-4 py-2.5 flex flex-wrap items-center justify-between gap-3">
        <div className="flex items-center gap-3">
          <div className="w-8 h-8 rounded-lg bg-emerald-500/15 border border-emerald-500/40 flex items-center justify-center text-emerald-400 font-mono font-bold text-sm">
            CD
          </div>
          <div>
            <div className="flex items-center gap-2">
              <h1 className="text-sm md:text-base font-semibold tracking-tight text-white">
                IBKR Alert · CD buy 盘中提醒
              </h1>
              <span className="hidden sm:inline-flex items-center gap-1 px-2 py-0.5 rounded-full bg-slate-800 border border-[#1F2937] text-[10px] font-mono text-emerald-400">
                <Lock className="w-2.5 h-2.5" />
                v1 · 只读行情 (无下单通道)
              </span>
            </div>
            <p className="text-[10px] font-mono text-gray-500">
              ibapi =6.2.0 · 独立 Rust 程序 · 非合并数据 (Cboe One + IEX)
            </p>
          </div>
        </div>

        <div className="flex flex-wrap items-center gap-2 md:gap-3">
          {/* IB Gateway 连接状态切换按钮 */}
          <button
            onClick={cycleConnState}
            title="点击切换模拟 正常/1101/1102/失败 状态"
            className={`inline-flex items-center gap-2 px-2.5 py-1.5 rounded-md border text-xs font-mono transition ${connMeta.border} ${connMeta.color}`}
          >
            <span className={`w-2 h-2 rounded-full animate-pulse ${connMeta.dot}`} />
            <span>{connMeta.label}</span>
          </button>

          {/* Data Farm 状态 */}
          <div className="hidden lg:flex items-center gap-2 px-2.5 py-1.5 rounded-md bg-[#111622] border border-[#1F2937] text-[11px] font-mono">
            <span className="text-blue-400">usfarm: OK</span>
            <span className="text-gray-600">|</span>
            <span className="text-blue-400">ushmds: OK</span>
          </div>

          {/* 美东时间 ET 实时时钟 */}
          <div className="flex items-center gap-1.5 px-2.5 py-1.5 rounded-md bg-[#111622] border border-[#1F2937] text-[11px] font-mono text-gray-300">
            <Clock className="w-3.5 h-3.5 text-emerald-400" />
            <span>{etTime || '加载 ET...'}</span>
            <span className="hidden xl:inline text-gray-500">(按 ET 整分归桶)</span>
          </div>

          {/* 模拟盘中信号命中按钮 */}
          <button
            onClick={triggerMockSignal}
            className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-md bg-emerald-600 hover:bg-emerald-500 text-white text-xs font-medium transition shadow-lg shadow-emerald-900/30"
          >
            <Zap className="w-3.5 h-3.5" />
            模拟盘中信号命中
          </button>
        </div>
      </header>

      <div className="flex flex-1 overflow-hidden">
        {/* 左侧导航栏 */}
        <aside className="w-16 md:w-56 shrink-0 bg-[#111622] border-r border-[#1F2937] flex flex-col justify-between py-3">
          <nav className="space-y-1 px-2">
            {[
              { id: 'monitor', label: '盘中监控 (Live)', icon: Activity },
              { id: 'discord', label: 'Discord 推送预览', icon: MessageSquare, badge: discordMessages.length },
              { id: 'prereq', label: '前置与决策 (P-1~8)', icon: CheckSquare, badge: `${prereqs.filter(p => p.done).length}/8` },
              { id: 'logs', label: '系统日志与状态', icon: Terminal }
            ].map(item => {
              const Icon = item.icon;
              const active = activeTab === item.id;
              return (
                <button
                  key={item.id}
                  onClick={() => setActiveTab(item.id)}
                  className={`w-full flex items-center justify-between px-3 py-2.5 rounded-lg text-xs font-medium transition ${
                    active
                      ? 'bg-emerald-500/15 text-emerald-300 border border-emerald-500/30'
                      : 'text-gray-400 hover:bg-[#1A2233] hover:text-gray-200 border border-transparent'
                  }`}
                >
                  <div className="flex items-center gap-2.5">
                    <Icon className="w-4 h-4 shrink-0" />
                    <span className="hidden md:inline">{item.label}</span>
                  </div>
                  {item.badge !== undefined && (
                    <span className={`hidden md:inline font-mono text-[10px] px-1.5 py-0.5 rounded ${
                      active ? 'bg-emerald-500/20 text-emerald-300' : 'bg-[#0B0E14] text-gray-500'
                    }`}>
                      {item.badge}
                    </span>
                  )}
                </button>
              );
            })}
          </nav>

          <div className="hidden md:block px-3">
            <div className="p-3 rounded-lg bg-[#0B0E14] border border-[#1F2937] space-y-1.5">
              <div className="flex items-center gap-1.5 text-[11px] font-mono text-gray-400">
                <ShieldCheck className="w-3.5 h-3.5 text-emerald-400" />
                硬边界已锁死
              </div>
              <p className="text-[10px] text-gray-500 leading-relaxed">
                无下单/撤单通道 · 不查持仓盈亏 · 不进主仓库 Python 链路 · 仅读行情。
              </p>
            </div>
          </div>
        </aside>

        {/* 主内容区 */}
        <main className="flex-1 overflow-y-auto p-4 md:p-5 space-y-5">
          {/* 视图 1：盘中监控 */}
          {activeTab === 'monitor' && (
            <>
              {/* KPI 卡片 */}
              <div className="grid grid-cols-2 lg:grid-cols-4 gap-3">
                <div className="bg-[#111622] border border-[#1F2937] rounded-xl p-4">
                  <div className="text-xs text-gray-400 flex items-center justify-between">
                    <span>监控标的数</span>
                    <Layers className="w-4 h-4 text-blue-400" />
                  </div>
                  <div className="mt-2 flex items-baseline gap-2">
                    <span className="text-2xl font-mono font-bold text-white">8</span>
                    <span className="text-xs font-mono text-gray-500">
                      / {decisions.d9 === 'MVP' ? 'MVP 重点票' : '全量 179'}
                    </span>
                  </div>
                  <div className="mt-1 text-[10px] font-mono text-amber-400">
                    2 只异常跳过 (歧义/无权限)
                  </div>
                </div>

                <div className="bg-[#111622] border border-[#1F2937] rounded-xl p-4">
                  <div className="text-xs text-gray-400 flex items-center justify-between">
                    <span>今日命中 CD buy</span>
                    <Zap className="w-4 h-4 text-emerald-400" />
                  </div>
                  <div className="mt-2 flex items-baseline gap-2">
                    <span className="text-2xl font-mono font-bold text-emerald-400">{hitCount}</span>
                    <span className="text-xs font-mono text-gray-500">已收盘 bar</span>
                  </div>
                  <div className="mt-1 text-[10px] font-mono text-gray-500">
                    不 repaint · 仅收盘确认
                  </div>
                </div>

                <div className="bg-[#111622] border border-[#1F2937] rounded-xl p-4">
                  <div className="text-xs text-gray-400 flex items-center justify-between">
                    <span>Discord 推送 / state</span>
                    <MessageSquare className="w-4 h-4 text-purple-400" />
                  </div>
                  <div className="mt-2 flex items-baseline gap-2">
                    <span className="text-2xl font-mono font-bold text-purple-300">
                      {pendingRetryMsg ? '92%' : '100%'}
                    </span>
                    <span className="text-xs font-mono text-gray-500">
                      state: {stateRecords.length} 条
                    </span>
                  </div>
                  <div className="mt-1 text-[10px] font-mono text-gray-500">
                    推送成功后才写去重键
                  </div>
                </div>

                <div className="bg-[#111622] border border-[#1F2937] rounded-xl p-4">
                  <div className="text-xs text-gray-400 flex items-center justify-between">
                    <span>Pacing 限流水位</span>
                    <Activity className="w-4 h-4 text-blue-400" />
                  </div>
                  <div className="mt-2 flex items-baseline gap-2">
                    <span className="text-2xl font-mono font-bold text-white">{pacingCount}</span>
                    <span className="text-xs font-mono text-gray-500">/ 60 (10min)</span>
                  </div>
                  <div className="mt-2 h-1.5 w-full bg-[#0B0E14] rounded-full overflow-hidden">
                    <div
                      className="h-full bg-blue-500 transition-all"
                      style={{ width: `${(pacingCount / 60) * 100}%` }}
                    />
                  </div>
                </div>
              </div>

              {/* 标的 × 周期信号矩阵 */}
              <div className="bg-[#111622] border border-[#1F2937] rounded-xl overflow-hidden">
                <div className="px-4 py-3 border-b border-[#1F2937] flex flex-wrap items-center justify-between gap-2">
                  <div>
                    <h2 className="text-sm font-semibold text-white">标的 × 周期信号矩阵</h2>
                    <p className="text-[11px] font-mono text-gray-500">
                      点击任意行查看 K 线与 MACD DIF 收敛示意 · 趋势基于 5ATR 摆动点抬高
                    </p>
                  </div>
                  <div className="flex items-center gap-3 text-[11px] font-mono text-gray-400">
                    <span className="flex items-center gap-1"><span className="w-2 h-2 rounded-full bg-emerald-400" /> 命中</span>
                    <span className="flex items-center gap-1"><span className="w-2 h-2 rounded-full bg-amber-400" /> 缺口Unknown</span>
                    <span className="flex items-center gap-1"><span className="w-2 h-2 rounded-full bg-rose-400" /> 歧义/无权限</span>
                  </div>
                </div>

                <div className="overflow-x-auto">
                  <table className="w-full text-left border-collapse">
                    <thead>
                      <tr className="bg-[#0B0E14] text-[11px] font-mono text-gray-400 border-b border-[#1F2937]">
                        <th className="py-2.5 px-4">Ticker (STK/SMART/USD)</th>
                        <th className="py-2.5 px-3">日线趋势</th>
                        <th className="py-2.5 px-3">周线趋势</th>
                        <th className="py-2.5 px-3 text-center">30m</th>
                        <th className="py-2.5 px-3 text-center">1h</th>
                        <th className="py-2.5 px-3 text-center">2h</th>
                        <th className="py-2.5 px-3 text-center">4h</th>
                        <th className="py-2.5 px-3 text-center">日线</th>
                        <th className="py-2.5 px-4 text-right">最新状态 / 操作</th>
                      </tr>
                    </thead>
                    <tbody className="divide-y divide-[#1F2937]/70 text-xs">
                      {tickers.map(row => (
                        <tr
                          key={row.symbol}
                          onClick={() => setSelectedTicker(row)}
                          className="hover:bg-[#172033] cursor-pointer transition"
                        >
                          <td className="py-3 px-4">
                            <div className="flex items-center gap-2">
                              <span className="font-mono font-bold text-white">{row.symbol}</span>
                              {row.price && (
                                <span className="font-mono text-[11px] text-gray-400">${row.price.toFixed(2)}</span>
                              )}
                            </div>
                            <div className="text-[10px] font-mono text-gray-500">{row.secType}</div>
                          </td>
                          <td className="py-3 px-3 font-mono text-[11px]">
                            {row.dailyTrend === true && <span className="text-emerald-400">趋势在</span>}
                            {row.dailyTrend === false && <span className="text-gray-500">不在</span>}
                            {row.dailyTrend === null && <span className="text-gray-600">--</span>}
                          </td>
                          <td className="py-3 px-3 font-mono text-[11px]">
                            {row.weeklyTrend === true && <span className="text-emerald-400">趋势在</span>}
                            {row.weeklyTrend === false && <span className="text-gray-500">不在</span>}
                            {row.weeklyTrend === null && <span className="text-gray-600">--</span>}
                          </td>
                          <td className="py-3 px-3 text-center">{renderCell(row.signals['30m'], '30m')}</td>
                          <td className="py-3 px-3 text-center">{renderCell(row.signals['1h'], '1h')}</td>
                          <td className="py-3 px-3 text-center">{renderCell(row.signals['2h'], '2h')}</td>
                          <td className="py-3 px-3 text-center">{renderCell(row.signals['4h'], '4h')}</td>
                          <td className="py-3 px-3 text-center">{renderCell(row.signals['Day'], 'Day')}</td>
                          <td className="py-3 px-4 text-right font-mono text-[11px]">
                            {row.alertStatus === 'ambiguous' ? (
                              <span className="inline-flex items-center gap-1 px-2 py-0.5 rounded bg-amber-500/10 border border-amber-500/30 text-amber-300">
                                <AlertTriangle className="w-3 h-3" /> 合约歧义·已跳过告警
                              </span>
                            ) : row.alertStatus === 'no_perm' ? (
                              <span className="inline-flex items-center gap-1 px-2 py-0.5 rounded bg-rose-500/10 border border-rose-500/30 text-rose-300">
                                <XCircle className="w-3 h-3" /> 10089 无行情权限·跳过不填0
                              </span>
                            ) : (
                              <span className="inline-flex items-center gap-1 text-blue-400 hover:text-blue-300">
                                详情 <ArrowUpRight className="w-3 h-3" />
                              </span>
                            )}
                          </td>
                        </tr>
                      ))}
                    </tbody>
                  </table>
                </div>
              </div>
            </>
          )}

          {/* 视图 2：Discord 推送预览 */}
          {activeTab === 'discord' && (
            <div className="grid grid-cols-1 lg:grid-cols-3 gap-4">
              <div className="lg:col-span-2 bg-[#111622] border border-[#1F2937] rounded-xl flex flex-col overflow-hidden">
                <div className="px-4 py-3 bg-[#0B0E14] border-b border-[#1F2937] flex items-center justify-between">
                  <div className="flex items-center gap-2 font-mono text-sm text-white">
                    <span className="text-purple-400 font-bold">#</span>
                    <span>ibkr-cd-buy-alert</span>
                    <span className="text-[10px] px-2 py-0.5 rounded bg-purple-500/15 border border-purple-500/30 text-purple-300">
                      Webhook Bot
                    </span>
                  </div>
                  <span className="text-[11px] font-mono text-gray-500">
                    去重键: &#123;票, 周期, bar_ts&#125;
                  </span>
                </div>

                <div className="p-4 space-y-3 max-h-[520px] overflow-y-auto">
                  {discordMessages.map(msg => (
                    <div
                      key={msg.id}
                      className={`p-3.5 rounded-lg border-l-4 ${
                        msg.status === 'failed'
                          ? 'bg-rose-500/5 border-rose-500'
                          : 'bg-[#0B0E14] border-purple-500'
                      }`}
                    >
                      <div className="flex items-center justify-between mb-2">
                        <div className="flex items-center gap-2">
                          <span className="font-mono font-bold text-white text-sm">
                            🚨 CD buy 命中 · {msg.ticker} ({msg.timeframe})
                          </span>
                          <span className="px-1.5 py-0.5 rounded bg-emerald-500/15 text-emerald-300 font-mono text-[10px]">
                            第 {msg.count} 次
                          </span>
                        </div>
                        <span className={`font-mono text-[10px] ${
                          msg.status === 'failed' ? 'text-rose-400' : 'text-gray-500'
                        }`}>
                          {msg.status === 'failed' ? '推送失败 · 未写 state' : `已送达 ${msg.sentAt}`}
                        </span>
                      </div>
                      <div className="grid grid-cols-1 sm:grid-cols-2 gap-1.5 text-[11px] font-mono text-gray-300">
                        <div>信号时间: <span className="text-white">{msg.signalTime}</span></div>
                        <div>趋势参照: <span className="text-emerald-400">{msg.trendRef}</span></div>
                        <div>收敛特征: <span className="text-purple-300">{msg.difChange}</span></div>
                        <div>去重键: <span className="text-gray-400">{msg.dedupKey}</span></div>
                      </div>
                    </div>
                  ))}
                </div>
              </div>

              <div className="space-y-4">
                <div className="bg-[#111622] border border-[#1F2937] rounded-xl p-4 space-y-3">
                  <h3 className="text-sm font-semibold text-white flex items-center gap-2">
                    <Send className="w-4 h-4 text-purple-400" />
                    推送失败重试模拟
                  </h3>
                  <p className="text-xs text-gray-400 leading-relaxed">
                    PRD §3.3 硬要求：<span className="text-white font-mono">state.json</span> 必须在推送成功后才写「已推」，否则会真丢信号。
                  </p>
                  <div className="flex flex-col gap-2">
                    <button
                      onClick={simulateFailedPush}
                      disabled={!!pendingRetryMsg}
                      className="w-full py-2 px-3 rounded-lg bg-rose-500/15 hover:bg-rose-500/25 disabled:opacity-40 border border-rose-500/40 text-rose-300 text-xs font-mono transition"
                    >
                      模拟一次推送失败 (不写 state)
                    </button>
                    <button
                      onClick={retryFailedPush}
                      disabled={!pendingRetryMsg}
                      className="w-full py-2 px-3 rounded-lg bg-emerald-600 hover:bg-emerald-500 disabled:opacity-40 text-white text-xs font-mono transition flex items-center justify-center gap-1.5"
                    >
                      <RotateCcw className="w-3.5 h-3.5" />
                      网络恢复后补推并写 state
                    </button>
                  </div>
                </div>

                <div className="bg-[#111622] border border-[#1F2937] rounded-xl p-4 space-y-2.5">
                  <h3 className="text-sm font-semibold text-white">回补规则说明 (PRD §3.3)</h3>
                  <ul className="space-y-2 text-xs text-gray-400">
                    <li className="p-2 rounded bg-[#0B0E14] border border-[#1F2937]">
                      <span className="text-emerald-400 font-mono font-semibold">关几分钟 ~ 几小时：</span>
                      拉当交易日开盘至今 K 线逐根补算，靠 state.json 去重只推没推过的。
                    </li>
                    <li className="p-2 rounded bg-[#0B0E14] border border-[#1F2937]">
                      <span className="text-amber-400 font-mono font-semibold">关好几天：</span>
                      只补当天，前几天的不推 Discord（避免过期信号轰炸）。
                    </li>
                    <li className="p-2 rounded bg-[#0B0E14] border border-[#1F2937]">
                      <span className="text-blue-400 font-mono font-semibold">历史复盘：</span>
                      走本地合并 kline 离线文件，不推 Discord。
                    </li>
                  </ul>
                </div>
              </div>
            </div>
          )}

          {/* 视图 3：前置条件与决策 */}
          {activeTab === 'prereq' && (
            <div className="space-y-5">
              {/* D-1 / D-2 / D-9 关键待定决策 */}
              <div className="grid grid-cols-1 md:grid-cols-3 gap-4">
                <div className="bg-[#111622] border border-[#1F2937] rounded-xl p-4 space-y-3">
                  <div className="flex items-center justify-between">
                    <span className="font-mono text-xs text-amber-400 font-bold">D-1</span>
                    <span className="text-[10px] font-mono text-gray-500">盘中拿 K 线方式</span>
                  </div>
                  <div className="space-y-2 text-xs">
                    {[
                      { id: 'A', label: 'A. 订阅 5s bar 本地聚合' },
                      { id: 'B', label: 'B. 定时拉 historical_data 原生 bar (推荐)' }
                    ].map(opt => (
                      <button
                        key={opt.id}
                        onClick={() => setDecisions(prev => ({ ...prev, d1: opt.id }))}
                        className={`w-full text-left p-2.5 rounded-lg border font-mono text-[11px] transition ${
                          decisions.d1 === opt.id
                            ? 'bg-emerald-500/15 border-emerald-500/40 text-emerald-300'
                            : 'bg-[#0B0E14] border-[#1F2937] text-gray-400'
                        }`}
                      >
                        {opt.label}
                      </button>
                    ))}
                  </div>
                </div>

                <div className="bg-[#111622] border border-[#1F2937] rounded-xl p-4 space-y-3">
                  <div className="flex items-center justify-between">
                    <span className="font-mono text-xs text-amber-400 font-bold">D-2</span>
                    <span className="text-[10px] font-mono text-gray-500">标的清单来源</span>
                  </div>
                  <div className="space-y-2 text-xs">
                    {[
                      { id: 'A', label: 'A. 独立配置手动同步 (推荐)' },
                      { id: 'B', label: 'B. 程序直读仓库 watchlist_*.txt' }
                    ].map(opt => (
                      <button
                        key={opt.id}
                        onClick={() => setDecisions(prev => ({ ...prev, d2: opt.id }))}
                        className={`w-full text-left p-2.5 rounded-lg border font-mono text-[11px] transition ${
                          decisions.d2 === opt.id
                            ? 'bg-emerald-500/15 border-emerald-500/40 text-emerald-300'
                            : 'bg-[#0B0E14] border-[#1F2937] text-gray-400'
                        }`}
                      >
                        {opt.label}
                      </button>
                    ))}
                  </div>
                </div>

                <div className="bg-[#111622] border border-[#1F2937] rounded-xl p-4 space-y-3">
                  <div className="flex items-center justify-between">
                    <span className="font-mono text-xs text-amber-400 font-bold">D-9</span>
                    <span className="text-[10px] font-mono text-gray-500">标的规模</span>
                  </div>
                  <div className="space-y-2 text-xs">
                    {[
                      { id: 'MVP', label: 'MVP 几只重点票 (推荐)' },
                      { id: 'ALL', label: '全量 179 只 (line 额度吃紧)' }
                    ].map(opt => (
                      <button
                        key={opt.id}
                        onClick={() => setDecisions(prev => ({ ...prev, d9: opt.id }))}
                        className={`w-full text-left p-2.5 rounded-lg border font-mono text-[11px] transition ${
                          decisions.d9 === opt.id
                            ? 'bg-emerald-500/15 border-emerald-500/40 text-emerald-300'
                            : 'bg-[#0B0E14] border-[#1F2937] text-gray-400'
                        }`}
                      >
                        {opt.label}
                      </button>
                    ))}
                  </div>
                </div>
              </div>

              {/* 阻塞前置清单 P-1 ~ P-8 */}
              <div className="bg-[#111622] border border-[#1F2937] rounded-xl overflow-hidden">
                <div className="px-4 py-3 border-b border-[#1F2937] flex items-center justify-between">
                  <h2 className="text-sm font-semibold text-white">阻塞前置条件清单 (P-1 ~ P-8)</h2>
                  <span className="text-xs font-mono text-emerald-400">
                    已绿灯 {prereqs.filter(p => p.done).length} / 8
                  </span>
                </div>
                <div className="divide-y divide-[#1F2937]/70">
                  {prereqs.map(item => (
                    <div
                      key={item.id}
                      onClick={() => setPrereqs(prev => prev.map(p => (p.id === item.id ? { ...p, done: !p.done } : p)))}
                      className="p-3.5 flex items-start gap-3 hover:bg-[#172033] cursor-pointer transition"
                    >
                      <input
                        type="checkbox"
                        checked={item.done}
                        onChange={() => {}}
                        className="mt-1 accent-emerald-500"
                      />
                      <div className="flex-1 min-w-0">
                        <div className="flex flex-wrap items-center gap-2">
                          <span className="font-mono text-xs font-bold text-gray-300">{item.id}</span>
                          <span className={`text-xs font-medium ${item.done ? 'line-through text-gray-500' : 'text-white'}`}>
                            {item.title}
                          </span>
                          <span className={`px-2 py-0.5 rounded font-mono text-[10px] ${
                            item.done
                              ? 'bg-emerald-500/15 text-emerald-300 border border-emerald-500/30'
                              : 'bg-amber-500/15 text-amber-300 border border-amber-500/30'
                          }`}>
                            {item.done ? '已确认' : item.status}
                          </span>
                        </div>
                        <p className="mt-1 text-[11px] text-gray-500">
                          不解决后果：{item.consequence}
                        </p>
                      </div>
                    </div>
                  ))}
                </div>
              </div>
            </div>
          )}

          {/* 视图 4：系统日志与状态 */}
          {activeTab === 'logs' && (
            <div className="grid grid-cols-1 lg:grid-cols-3 gap-4">
              <div className="lg:col-span-2 bg-[#111622] border border-[#1F2937] rounded-xl flex flex-col overflow-hidden">
                <div className="px-4 py-3 border-b border-[#1F2937] flex flex-wrap items-center justify-between gap-2">
                  <div className="flex items-center gap-2 text-sm font-semibold text-white">
                    <Filter className="w-4 h-4 text-blue-400" />
                    错误语义分桶日志
                  </div>
                  <div className="flex flex-wrap gap-1.5">
                    {['全部', 'Fatal', 'Recoverable', 'NoData', 'Warn', 'Info', 'Unknown'].map(b => (
                      <button
                        key={b}
                        onClick={() => setLogFilter(b)}
                        className={`px-2 py-1 rounded text-[10px] font-mono transition border ${
                          logFilter === b
                            ? 'bg-blue-500/20 border-blue-500/50 text-blue-300'
                            : 'bg-[#0B0E14] border-[#1F2937] text-gray-400 hover:text-gray-200'
                        }`}
                      >
                        {b}
                      </button>
                    ))}
                  </div>
                </div>

                <div className="p-3 space-y-1.5 font-mono text-[11px] max-h-[500px] overflow-y-auto bg-[#0B0E14]">
                  {filteredLogs.map(log => {
                    const colorMap = {
                      Fatal: 'text-rose-400',
                      Recoverable: 'text-amber-400',
                      NoData: 'text-orange-300',
                      Warn: 'text-yellow-300',
                      Info: 'text-blue-400',
                      Unknown: 'text-purple-300'
                    };
                    return (
                      <div key={log.id} className="flex gap-2 px-2 py-1.5 rounded hover:bg-[#111622]">
                        <span className="text-gray-500 shrink-0">{log.ts}</span>
                        <span className={`w-24 shrink-0 font-semibold ${colorMap[log.bucket]}`}>[{log.bucket}]</span>
                        <span className="text-gray-400 w-12 shrink-0">{log.code}</span>
                        <span className="text-gray-200 break-all">{log.msg}</span>
                      </div>
                    );
                  })}
                </div>
              </div>

              <div className="space-y-4">
                <div className="bg-[#111622] border border-[#1F2937] rounded-xl p-4 space-y-3">
                  <div className="flex items-center justify-between">
                    <h3 className="text-xs font-mono font-bold text-white flex items-center gap-1.5">
                      <FileJson className="w-4 h-4 text-emerald-400" />
                      state.json 去重表 (保留 7 天)
                    </h3>
                    <span className="text-[10px] font-mono text-gray-500">{stateRecords.length} 条</span>
                  </div>
                  <div className="space-y-1.5 max-h-60 overflow-y-auto">
                    {stateRecords.map((rec, i) => (
                      <div key={i} className="p-2 rounded bg-[#0B0E14] border border-[#1F2937] font-mono text-[10px] flex justify-between items-center">
                        <span className="text-emerald-300 truncate">{rec.key}</span>
                        <span className="text-gray-500 shrink-0 ml-2">{rec.ttl}</span>
                      </div>
                    ))}
                  </div>
                </div>

                <div className="bg-[#111622] border border-[#1F2937] rounded-xl p-4 space-y-2.5">
                  <h3 className="text-xs font-mono font-bold text-white flex items-center gap-1.5">
                    <Database className="w-4 h-4 text-blue-400" />
                    data/contracts.json 缓存摘要
                  </h3>
                  <div className="p-2.5 rounded bg-[#0B0E14] border border-[#1F2937] font-mono text-[10px] text-gray-400 space-y-1">
                    <div>NVDA → conId: <span className="text-white">4815747</span></div>
                    <div>AAPL → conId: <span className="text-white">265598</span></div>
                    <div>MSFT → conId: <span className="text-white">272093</span></div>
                    <div>QQQ  → conId: <span className="text-white">320227571</span></div>
                    <div className="text-amber-400 pt-1">BABA → 未缓存 (歧义跳过)</div>
                  </div>
                </div>
              </div>
            </div>
          )}
        </main>
      </div>

      {/* 右侧详情抽屉 Drawer */}
      {selectedTicker && (
        <div className="fixed inset-0 z-40 flex justify-end bg-black/50 backdrop-blur-[1px]">
          <div className="w-full max-w-md bg-[#111622] border-l border-[#1F2937] h-full flex flex-col shadow-2xl">
            <div className="px-4 py-3 border-b border-[#1F2937] flex items-center justify-between">
              <div>
                <div className="flex items-center gap-2">
                  <span className="font-mono font-bold text-lg text-white">{selectedTicker.symbol}</span>
                  <span className="text-xs font-mono text-gray-400">{selectedTicker.name}</span>
                </div>
                <div className="text-[10px] font-mono text-gray-500">
                  {selectedTicker.secType} · conId: {selectedTicker.conId ?? '未解析'}
                </div>
              </div>
              <button
                onClick={() => setSelectedTicker(null)}
                className="p-1.5 rounded-lg hover:bg-[#1F2937] text-gray-400 hover:text-white"
              >
                <X className="w-4 h-4" />
              </button>
            </div>

            <div className="p-4 overflow-y-auto space-y-4 flex-1">
              {selectedTicker.errorMsg ? (
                <div className="p-3 rounded-lg bg-rose-500/10 border border-rose-500/30 text-xs font-mono text-rose-300 flex items-start gap-2">
                  <AlertOctagon className="w-4 h-4 shrink-0 mt-0.5" />
                  <span>{selectedTicker.errorMsg}</span>
                </div>
              ) : (
                <SignalMiniChart ticker={selectedTicker} />
              )}

              <div className="p-3 rounded-lg bg-amber-500/10 border border-amber-500/30 text-[11px] text-amber-200 leading-relaxed">
                <div className="font-mono font-bold mb-1 flex items-center gap-1.5">
                  <AlertTriangle className="w-3.5 h-3.5" />
                  数据精度风险提醒 (PRD §4.6)
                </div>
                收盘后需用本地合并 kline 复核（IBKR 美股免费实时为非合并数据 Cboe One + IEX，High/Low 可能与 TradingView/富途不同，影响 5ATR 判定）。
              </div>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}