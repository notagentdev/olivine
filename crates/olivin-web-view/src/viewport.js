    // A bounded, deliberately incomplete rendering of the visible DOM. It does not
    // fetch resources or enter frames, shadow roots, editable fields, or private DOM.
    const width = Math.max(1, Math.floor(window.innerWidth));
    const height = Math.max(1, Math.floor(window.innerHeight));
    const scale = Math.min(1, 1600 / width, 1200 / height);
    const outputWidth = Math.max(1, Math.floor(width * scale));
    const outputHeight = Math.max(1, Math.floor(height * scale));
    const canvas = document.createElement('canvas');
    canvas.width = outputWidth;
    canvas.height = outputHeight;
    const context = canvas.getContext('2d');
    if (!context) return fail('viewport rendering is unavailable');
    context.scale(outputWidth / width, outputHeight / height);
    context.fillStyle = '#fff';
    context.fillRect(0, 0, width, height);
    const skipped = new Set(['SCRIPT', 'STYLE', 'NOSCRIPT', 'TEMPLATE', 'IFRAME', 'FRAME', 'INPUT', 'TEXTAREA', 'SELECT', 'OPTION', 'VIDEO', 'AUDIO', 'OBJECT', 'EMBED']);
    const privateElement = (el) => skipped.has(el.tagName) || el.isContentEditable
      || el.hasAttribute('data-private') || el.hasAttribute('data-sensitive')
      || el.hasAttribute('data-olivin-private') || el.getAttribute('aria-hidden') === 'true'
      || el.hasAttribute('hidden');
    const intersect = (a, b) => ({ left: Math.max(a.left, b.left), top: Math.max(a.top, b.top),
      right: Math.min(a.right, b.right), bottom: Math.min(a.bottom, b.bottom) });
    const nonempty = (r) => r.right > r.left && r.bottom > r.top;
    const visibleRect = { left: 0, top: 0, right: width, bottom: height };
    const stack = document.documentElement ? [{ node: document.documentElement, clip: visibleRect }] : [];
    let nodes = 0;
    let characters = 0;
    while (stack.length && nodes < 5000 && characters < 12000) {
      const item = stack.pop();
      const node = item.node;
      nodes++;
      if (node.nodeType === Node.TEXT_NODE) {
        const parent = node.parentElement;
        if (!parent || !node.nodeValue || !node.nodeValue.trim()) continue;
        const style = getComputedStyle(parent);
        if (style.visibility !== 'visible' || style.display === 'none' || Number(style.opacity) === 0) continue;
        const length = Math.min(node.nodeValue.length, 12000 - characters);
        characters += length;
        const range = document.createRange();
        context.save();
        context.beginPath();
        context.rect(item.clip.left, item.clip.top, item.clip.right - item.clip.left, item.clip.bottom - item.clip.top);
        context.clip();
        context.fillStyle = style.color;
        context.font = `${style.fontStyle} ${style.fontWeight} ${style.fontSize} ${style.fontFamily}`;
        context.textBaseline = 'top';
        // Per-character ranges preserve line wrapping and avoid drawing invisible text.
        for (let i = 0; i < length; i++) {
          range.setStart(node, i);
          range.setEnd(node, i + 1);
          const rect = range.getBoundingClientRect();
          if (rect.width > 0 && rect.height > 0 && nonempty(intersect(item.clip, rect))) {
            context.fillText(node.nodeValue.substring(i, i + 1), rect.left, rect.top);
          }
        }
        context.restore();
        continue;
      }
      if (node.nodeType !== Node.ELEMENT_NODE || privateElement(node)) continue;
      const style = getComputedStyle(node);
      if (style.display === 'none' || style.visibility !== 'visible' || Number(style.opacity) === 0) continue;
      const rect = node.getBoundingClientRect();
      const own = intersect(item.clip, rect);
      context.save();
      context.beginPath();
      context.rect(item.clip.left, item.clip.top, item.clip.right - item.clip.left, item.clip.bottom - item.clip.top);
      context.clip();
      if (nonempty(own) && rect.width > 0 && rect.height > 0) {
        context.globalAlpha = Math.max(0, Math.min(1, Number(style.opacity) || 0));
        context.fillStyle = style.backgroundColor;
        context.fillRect(rect.left, rect.top, rect.width, rect.height);
        const borders = [
          [style.borderTopWidth, style.borderTopColor, rect.left, rect.top, rect.width, 0],
          [style.borderBottomWidth, style.borderBottomColor, rect.left, rect.bottom, rect.width, 0],
          [style.borderLeftWidth, style.borderLeftColor, rect.left, rect.top, 0, rect.height],
          [style.borderRightWidth, style.borderRightColor, rect.right, rect.top, 0, rect.height],
        ];
        for (const [size, color, x, y, dx, dy] of borders) {
          const line = parseFloat(size);
          if (!(line > 0)) continue;
          context.strokeStyle = color;
          context.lineWidth = line;
          context.beginPath();
          context.moveTo(x, y);
          context.lineTo(x + dx, y + dy);
          context.stroke();
        }
        if (node instanceof HTMLImageElement && node.complete && node.naturalWidth > 0) {
          try {
            const source = new URL(node.currentSrc || node.src, document.baseURI);
            if (source.origin === location.origin && (source.protocol === 'https:' || source.protocol === 'http:')) {
              context.drawImage(node, rect.left, rect.top, rect.width, rect.height);
            }
          } catch (_) { /* A broken image is omitted. */ }
        } else if (node instanceof HTMLCanvasElement) {
          try { context.drawImage(node, rect.left, rect.top, rect.width, rect.height); } catch (_) { /* Omit it. */ }
        }
      }
      context.restore();
      let clip = item.clip;
      if (['hidden', 'clip', 'scroll', 'auto'].includes(style.overflowX)) {
        clip = { ...clip, left: Math.max(clip.left, rect.left), right: Math.min(clip.right, rect.right) };
      }
      if (['hidden', 'clip', 'scroll', 'auto'].includes(style.overflowY)) {
        clip = { ...clip, top: Math.max(clip.top, rect.top), bottom: Math.min(clip.bottom, rect.bottom) };
      }
      if (!nonempty(clip)) continue;
      for (let child = node.lastChild; child && stack.length + nodes < 5000; child = child.previousSibling) {
        stack.push({ node: child, clip });
      }
    }
    try {
      const encoded = canvas.toDataURL('image/png');
      const prefix = 'data:image/png;base64,';
      if (!encoded.startsWith(prefix)) return fail('viewport rendering failed');
      const data = encoded.substring(prefix.length);
      if (data.length > 4 * 1024 * 1024) return fail('viewport image is too large');
      return done({ mime: 'image/png', width: outputWidth, height: outputHeight, data });
    } catch (_) {
      return fail('viewport image cannot be exported');
    }
