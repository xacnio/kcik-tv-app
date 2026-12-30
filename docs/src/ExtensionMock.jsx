import React from 'react';
import './extension-popup.css';

// Static copy of the extension's toolbar popup (extension/chrome/src/pages/settings-view.js):
// same classes, English strings and icon paths. Two screens: Home and the Messenger category.

const ICONS = {
  general: ['M4 6h9', 'M17 6h3', 'M15 4v4', 'M4 12h3', 'M11 12h9', 'M9 10v4', 'M4 18h11', 'M19 18h1', 'M17 16v4'],
  chat: ['M5 4.5h14A2.5 2.5 0 0 1 21.5 7v8a2.5 2.5 0 0 1-2.5 2.5H10l-5 4v-4A2.5 2.5 0 0 1 2.5 15V7A2.5 2.5 0 0 1 5 4.5z', 'M7.5 9.5h9', 'M7.5 13h6'],
  player: ['M4.5 5h15a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2h-15a2 2 0 0 1-2-2V7a2 2 0 0 1 2-2z', 'M10 9.2v5.6l4.6-2.8z'],
  interface: ['M5 4h14a1.5 1.5 0 0 1 1.5 1.5v13A1.5 1.5 0 0 1 19 20H5a1.5 1.5 0 0 1-1.5-1.5v-13A1.5 1.5 0 0 1 5 4z', 'M3.5 9h17', 'M9.5 9v11'],
  messenger: [
    'M5 5.5h14a1.5 1.5 0 0 1 1.5 1.5v9a1.5 1.5 0 0 1-1.5 1.5H10l-4.5 3.5V17.5H5A1.5 1.5 0 0 1 3.5 16V7A1.5 1.5 0 0 1 5 5.5z',
    'M9.5 11.5v-1a2.5 2.5 0 0 1 5 0v1',
    'M9.5 11.5h5a1 1 0 0 1 1 1v2a1 1 0 0 1-1 1h-5a1 1 0 0 1-1-1v-2a1 1 0 0 1 1-1z',
  ],
  about: ['M12 3a9 9 0 1 0 0 18a9 9 0 1 0 0-18z', 'M12 11v5.5', 'M12 7.6v.01'],
  search: ['M10.5 4a6.5 6.5 0 1 0 0 13a6.5 6.5 0 1 0 0-13z', 'M15.5 15.5L20 20'],
  chev: ['M9 6l6 6-6 6'],
  chevDown: ['M6 9l6 6 6-6'],
  back: ['M15 5l-7 7 7 7'],
};

const Icon = ({ name, className }) => (
  <svg viewBox="0 0 24 24" aria-hidden="true" className={className}>
    {ICONS[name].map((d) => <path key={d} d={d} />)}
  </svg>
);

const Switch = ({ on }) => <span className={`switch${on ? ' on' : ''}`} />;

const CATEGORIES = [
  ['general', 'General', 0],
  ['messenger', 'Messenger', 1],
];

const Frame = ({ children, label }) => (
  <figure className="w-full max-w-[380px]">
    <div className="h-[560px] overflow-hidden rounded-[14px] border border-line bg-page" aria-hidden="true">
      {children}
    </div>
    <figcaption className="mt-3 text-[12px] text-muted">{label}</figcaption>
  </figure>
);

const HomeScreen = ({ logo }) => (
  <div className="kv">
    <div className="kv-top">
      <img className="kv-logo" src={logo} alt="" />
      <div className="kv-titles">
        <div className="kv-title">KCIKTV</div>
        <div className="kv-sub">Extra features for kick.com</div>
      </div>
      <Switch on />
    </div>
    <div className="kv-body">
      <div className="kv-sfield"><Icon name="search" /><span>Search features</span></div>
      <div className="kv-entry">
        <span className="kv-ficon live"><Icon name="messenger" /></span>
        <span className="kv-texts">
          <span className="kv-name">Encrypted messages</span>
          <span className="kv-desc">Open conversations</span>
        </span>
        <Icon name="chev" className="kv-chev" />
      </div>
      <div className="kv-label">Categories</div>
      <div className="kv-group">
        {CATEGORIES.map(([icon, name, n]) => (
          <div key={icon} className="kv-row">
            <Icon name={icon} className="kv-cicon" />
            <span className="kv-rname">{name}</span>
            {n > 0 && <span className="kv-cnt">{n}</span>}
            <Icon name="chev" className="kv-chev" />
          </div>
        ))}
      </div>
      <div className="kv-group kv-gap">
        <div className="kv-row">
          <Icon name="about" className="kv-cicon" />
          <span className="kv-rname">About</span>
          <Icon name="chev" className="kv-chev" />
        </div>
      </div>
    </div>
  </div>
);

const Control = ({ label, desc, children }) => (
  <div className="crow">
    <div className="ctexts">
      <span className="clabel">{label}</span>
      {desc && <div className="cdesc">{desc}</div>}
    </div>
    {children}
  </div>
);

const MessengerScreen = () => (
  <div className="kv">
    <div className="kv-top">
      <span className="kv-ibtn"><Icon name="back" /></span>
      <div className="kv-titles"><div className="kv-title">Messenger</div></div>
    </div>
    <div className="kv-body">
      <div className="kv-lead">Private messages with other KCIKTV users.</div>
      <div className="kv-cards">
        <div className="kv-card open">
          <div className="kv-chead">
            <span className="kv-ficon live"><Icon name="messenger" /></span>
            <div className="kv-texts">
              <div className="kv-name">Encrypted messages</div>
              <div className="kv-desc">End-to-end encrypted chats with other KCIKTV users, linked to the KCIKTV app on your phone.</div>
            </div>
            <span className="kv-more"><Icon name="chevDown" /></span>
            <Switch on />
          </div>
          <div className="kv-cbody">
            <div className="kv-controls">
              <Control label="Message buttons on profiles" desc={'An "Encrypted message" button by Follow on channels and on chat user cards.'}>
                <Switch on />
              </Control>
              <Control label="Desktop notifications" desc="New messages and requests show a notification when their chat isn't open.">
                <Switch on />
              </Control>
            </div>
            <div className="kv-controls kv-bridged">
              <Control label="Show when I'm online" desc="Only shared inside an open chat. When off, you don't see others' either.">
                <Switch on />
              </Control>
              <Control label="Read receipts" desc={"When off, you don't see others' either; \"delivered\" still shows."}>
                <Switch on />
              </Control>
              <Control label="Who can message me">
                <span className="cselect">Everyone, as a request<Icon name="chevDown" /></span>
              </Control>
            </div>
          </div>
        </div>
      </div>
    </div>
  </div>
);

export default function ExtensionMock({ logo, row }) {
  return (
    <div className={row ? 'flex items-start gap-6' : 'flex flex-col items-center gap-6 sm:flex-row sm:items-start sm:justify-center lg:justify-start'}>
      <Frame label="Toolbar popup, Home">
        <HomeScreen logo={logo} />
      </Frame>
      <Frame label="Messenger category, settings open">
        <MessengerScreen />
      </Frame>
    </div>
  );
}
