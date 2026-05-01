#!/usr/bin/env node
/**
 * Playwright 全自动调试脚本
 *
 * 用法:
 *   node scripts/playwright-debug.mjs
 *
 * 流程:
 *   1. 启动本地 HTTP 服务器 (vw-web/)
 *   2. 用 Chromium 打开游戏页面
 *   3. 点击 Start → 等 WASM 加载 → 截图
 *   4. 模拟鼠标拖拽 + WASD 移动相机 → 截图
 *   5. Console 执行诊断 JS → 输出结果
 *   6. 关闭浏览器和服务器
 */

import { chromium } from 'playwright'
import http from 'http'
import fs from 'fs'
import path from 'path'
import { fileURLToPath } from 'url'

const __dirname = path.dirname(fileURLToPath(import.meta.url))
const WEB_ROOT = path.resolve(__dirname, '../bins/vw-web')
const SCREENSHOT_DIR = path.resolve(__dirname, '../.playwright')

// ---- 1. 启动 HTTP 服务器 ----
function startServer(port) {
  const mime = {
    '.html': 'text/html',
    '.js': 'application/javascript',
    '.wasm': 'application/wasm',
    '.css': 'text/css',
    '.png': 'image/png',
    '.json': 'application/json',
  }

  const server = http.createServer((req, res) => {
    let filePath = path.join(WEB_ROOT, req.url === '/' ? '/index.html' : req.url)
    // 如果请求 /pkg/xxx，也到 vw-web/pkg/ 下找
    if (req.url.startsWith('/pkg/')) {
      filePath = path.join(WEB_ROOT, req.url)
    }

    const ext = path.extname(filePath).toLowerCase()
    const contentType = mime[ext] || 'application/octet-stream'

    fs.readFile(filePath, (err, data) => {
      if (err) {
        res.writeHead(404)
        res.end('Not found')
        return
      }
      res.writeHead(200, {
        'Content-Type': contentType,
        'Cross-Origin-Opener-Policy': 'same-origin',
        'Cross-Origin-Embedder-Policy': 'require-corp',
      })
      res.end(data)
    })
  })

  return new Promise((resolve) => {
    server.listen(port, () => {
      console.log(`[server] http://localhost:${port}`)
      resolve(server)
    })
  })
}

// ---- 主流程 ----
async function main() {
  const port = 8765
  const server = await startServer(port)

  // 确保截图目录存在
  if (!fs.existsSync(SCREENSHOT_DIR)) {
    fs.mkdirSync(SCREENSHOT_DIR, { recursive: true })
  }

  const browser = await chromium.launch({ headless: false }) // headless=false 方便看效果
  const context = await browser.newContext({
    viewport: { width: 1280, height: 720 },
  })
  const page = await context.newPage()

  // 监听 console 日志
  page.on('console', (msg) => {
    const text = msg.text()
    if (text.includes('vw-client') || text.includes('error') || text.includes('Error')) {
      console.log(`[browser console] ${msg.type()}: ${text}`)
    }
  })

  // ---- 2. 打开页面 ----
  console.log('[playwright] Opening page...')
  await page.goto(`http://localhost:${port}`)

  // 截图：初始页面（有 Start 按钮）
  await page.screenshot({
    path: path.join(SCREENSHOT_DIR, `debug-01-start-button.png`),
  })
  console.log('[playwright] Screenshot: start button')

  // ---- 3. 点击 Start ----
  console.log('[playwright] Clicking Start...')
  await page.click('#button-start')

  // 等待 canvas 出现（WASM 已加载并创建了 canvas）
  console.log('[playwright] Waiting for canvas...')
  await page.waitForSelector('canvas', { timeout: 30000 })

  // 给 WASM 一点初始化时间
  await page.waitForTimeout(2000)

  // 截图：WASM 加载后的画面
  await page.screenshot({
    path: path.join(SCREENSHOT_DIR, `debug-02-wasm-loaded.png`),
  })
  console.log('[playwright] Screenshot: wasm loaded')

  // ---- 4. Console 诊断 ----
  const canvasInfo = await page.evaluate(() => {
    const canvas = document.querySelector('canvas')
    if (!canvas) return { error: 'no canvas' }
    const gl = canvas.getContext('webgl2') || canvas.getContext('webgl')
    return {
      width: canvas.width,
      height: canvas.height,
      clientWidth: canvas.clientWidth,
      clientHeight: canvas.clientHeight,
      webgl: !!gl,
      webglRenderer: gl ? gl.getParameter(gl.RENDERER) : null,
    }
  })
  console.log('[playwright] Canvas info:', canvasInfo)

  // ---- 5. 模拟鼠标拖拽（转动相机）----
  console.log('[playwright] Simulating mouse look...')
  const canvasBox = await page.locator('canvas').boundingBox()
  if (canvasBox) {
    const cx = canvasBox.x + canvasBox.width / 2
    const cy = canvasBox.y + canvasBox.height / 2

    // 按下鼠标中键/左键拖拽
    await page.mouse.move(cx, cy)
    await page.mouse.down()
    await page.mouse.move(cx + 100, cy + 30, { steps: 10 })
    await page.mouse.up()
  }

  await page.waitForTimeout(500)

  // 截图：转动后的画面
  await page.screenshot({
    path: path.join(SCREENSHOT_DIR, `debug-03-after-look.png`),
  })
  console.log('[playwright] Screenshot: after look')

  // ---- 6. 模拟 WASD 走路 ----
  console.log('[playwright] Simulating WASD...')
  await page.keyboard.press('w')
  await page.waitForTimeout(200)
  await page.keyboard.press('w')
  await page.waitForTimeout(200)
  await page.keyboard.press('d')
  await page.waitForTimeout(200)

  await page.waitForTimeout(500)

  // 截图：移动后的画面
  await page.screenshot({
    path: path.join(SCREENSHOT_DIR, `debug-04-after-move.png`),
  })
  console.log('[playwright] Screenshot: after move')

  // ---- 7. 打开 F12 Console 执行诊断（可选）----
  // Playwright 无法直接"打开 F12"，但可以通过 CDP 或 evaluate 执行 JS
  const perfInfo = await page.evaluate(() => {
    return {
      memory: performance.memory
        ? {
            usedJSHeapSize: performance.memory.usedJSHeapSize,
            totalJSHeapSize: performance.memory.totalJSHeapSize,
          }
        : null,
      fps: (() => {
        // 简单估算：测量 1 秒内 requestAnimationFrame 次数
        return new Promise((resolve) => {
          let count = 0
          const start = performance.now()
          function tick() {
            count++
            if (performance.now() - start < 1000) {
              requestAnimationFrame(tick)
            } else {
              resolve(count)
            }
          }
          requestAnimationFrame(tick)
        })
      })(),
    }
  })
  console.log('[playwright] Perf info:', perfInfo)

  // ---- 8. 结束 ----
  console.log('[playwright] All done. Closing...')
  await browser.close()
  server.close()
  console.log('[playwright] Browser and server closed.')
}

main().catch((err) => {
  console.error(err)
  process.exit(1)
})
