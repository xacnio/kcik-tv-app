import React from 'react';

// Real screenshots of the apps (docs/public/shots). They were taken against a local demo server with made-up
// channels, chats and users; the category art is Kick's own.

const shot = (name) => `${import.meta.env.BASE_URL}shots/${name}.webp`;

const SIZES = {
  desktop: [1485, 895],
  android: [720, 1600],
  extension: [760, 780],
};

const sizeOf = (name) => SIZES[name.split('-')[0]] || [];

/** A desktop window screenshot. The app draws its own title bar, so only the edge and shadow are added. */
export const Window = ({ name, alt, eager = false, className = '' }) => {
  const [width, height] = sizeOf(name);
  return (
    <div
      className={`overflow-hidden rounded-[14px] border border-white/[0.12] bg-black shadow-[0_40px_120px_-20px_rgba(0,0,0,.8)] ${className}`}
    >
      <img
        src={shot(name)}
        alt={alt}
        width={width}
        height={height}
        loading={eager ? 'eager' : 'lazy'}
        fetchPriority={eager ? 'high' : undefined}
        decoding="async"
        className="block h-auto w-full"
      />
    </div>
  );
};

/** An Android screenshot in a plain phone bezel. Corners are in percent so the bezel scales with the width. */
export const Phone = ({ name, alt, eager = false, className = '' }) => {
  const [width, height] = sizeOf(name);
  return (
    <div
      className={`relative bg-[#17181b] p-[3%] shadow-[0_40px_100px_-20px_rgba(0,0,0,.85)] ring-1 ring-white/10 ${className}`}
      style={{ borderRadius: '15% / 6.8%' }}
    >
      <img
        src={shot(name)}
        alt={alt}
        width={width}
        height={height}
        loading={eager ? 'eager' : 'lazy'}
        decoding="async"
        className="block h-auto w-full bg-black"
        style={{ borderRadius: '12% / 5.4%' }}
      />
      <span className="absolute left-1/2 top-[2.1%] h-[2.6%] w-[5.6%] -translate-x-1/2 rounded-full bg-black ring-1 ring-white/10" />
    </div>
  );
};

/** The extension's toolbar popup. */
export const Popup = ({ name, alt, className = '' }) => {
  const [width, height] = sizeOf(name);
  return (
    <div
      className={`overflow-hidden rounded-[16px] border border-white/[0.12] bg-[#0b0c0e] shadow-[0_30px_90px_-20px_rgba(0,0,0,.85)] ${className}`}
    >
      <img src={shot(name)} alt={alt} width={width} height={height} loading="lazy" decoding="async" className="block h-auto w-full" />
    </div>
  );
};

/**
 * A crop of a screenshot inside a feature card. With `fill` it covers the space the card has left, anchored at
 * `position`; without it the picture keeps its own shape.
 */
export const Crop = ({ name, alt, fill = false, position = 'center', minHeight = 200 }) => (
  <div
    className={`relative overflow-hidden rounded-[14px] border border-white/[0.08] bg-black ${fill ? 'h-full' : ''}`}
    style={fill ? { minHeight } : undefined}
  >
    <img
      src={shot(name)}
      alt={alt}
      loading="lazy"
      decoding="async"
      className={fill ? 'absolute inset-0 h-full w-full object-cover' : 'block h-auto w-full'}
      style={fill ? { objectPosition: position } : undefined}
    />
  </div>
);

export const shotUrl = shot;
