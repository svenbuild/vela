/* SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved. */

function formatBytes (bytes) {
  if (bytes === 0) return "0 B";
  const units = ["B", "KB", "MB", "GB", "TB"];
  const unitIndex = Math.floor(Math.log(bytes) / Math.log(1024));
  return (bytes / Math.pow(1024, unitIndex)).toFixed(unitIndex > 0 ? 1 : 0) + " " + units[unitIndex];
}

// Also escapes quotes: file names end up in attribute values.
function escapeHtml (text) {
  return String(text)
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;")
    .replace(/'/g, "&#39;");
}

function renderBreadcrumb (pathStr) {
  breadcrumbEl.innerHTML = "";
  const rootBtn = document.createElement("button");
  rootBtn.className = "breadcrumb-segment" + (!pathStr ? " breadcrumb-current" : "");
  rootBtn.textContent = shareRootLabel;
  rootBtn.onclick = () => fetchListing("");
  breadcrumbEl.appendChild(rootBtn);

  if (pathStr) {
    const segments = pathStr.split("/").filter(Boolean);
    segments.forEach((segment, index) => {
      const separator = document.createElement("span");
      separator.className = "breadcrumb-separator";
      separator.textContent = "/";
      breadcrumbEl.appendChild(separator);

      const isLast = index === segments.length - 1;
      const btn = document.createElement("button");
      btn.className = "breadcrumb-segment" + (isLast ? " breadcrumb-current" : "");
      btn.textContent = segment;
      if (!isLast) {
        const targetPath = segments.slice(0, index + 1).join("/");
        btn.onclick = () => fetchListing(targetPath);
      }
      breadcrumbEl.appendChild(btn);
    });
  }
}
