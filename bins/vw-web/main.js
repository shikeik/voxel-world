import init, { main, request_pointer_lock, exit_pointer_lock, is_pointer_locked } from './pkg/vw_web.js'

const elementTargetButton = document.querySelector('#button-start')
const elementMain = document.querySelector('#main')

let isLocked = false

const updateLockState = () => {
  isLocked = !!document.pointerLockElement
}

document.addEventListener('pointerlockchange', updateLockState)
document.addEventListener('pointerlockerror', () => {
  console.error('[vw-web] Pointer lock failed')
})

const run = async () => {
  elementTargetButton.removeEventListener('click', run)
  elementMain.remove()

  const context = new AudioContext()
  if (context.state !== 'running') {
    await context.resume()
  }

  // 强制不缓存 wasm 文件
  await init({
    module_or_path: new Request('./pkg/vw_web_bg.wasm', { cache: 'no-store' }),
  })

  // 启动游戏主循环（会创建 canvas）
  main()

  // 等待 canvas 出现后再请求 pointer lock
  const tryLock = () => {
    const canvas = document.querySelector('canvas')
    if (canvas) {
      canvas.requestPointerLock()
    } else {
      setTimeout(tryLock, 50)
    }
  }
  tryLock()

  // 逗号键切换指针锁定
  document.addEventListener('keydown', (e) => {
    if (e.key === ',' || e.code === 'Comma') {
      const canvas = document.querySelector('canvas')
      if (!canvas) return
      if (is_pointer_locked()) {
        exit_pointer_lock()
      } else {
        request_pointer_lock()
      }
    }
  })
}

elementTargetButton.addEventListener('click', run, { once: true, passive: true })
