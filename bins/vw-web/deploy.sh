#!/bin/sh
# 一键部署脚本（POSIX sh 兼容）
# 可直接用 sh deploy.sh 运行

SERVER_IP="162.14.79.120"
PORT="5000"
SERVER_USER="ubuntu"
SSH_KEY="$HOME/.ssh/id_autologin"
REMOTE_BASE="/home/ubuntu/new-fight/sandtank"

printf "\n=== SandTank 部署脚本 ===\n"

# 前置检查
if [ ! -f "$SSH_KEY" ]; then
	echo "错误：SSH 密钥不存在: $SSH_KEY"
	exit 1
fi

# 1. 本地构建前端
printf "[1/5] 本地构建前端...\n"
npm run build

# 2. 打包服务端为单文件 JS
printf "[2/5] 打包服务端...\n"
node scripts/gen-build-info.mjs
node scripts/gen-build-info.mjs --server
npx esbuild src/apps/tank/server/main.ts \
  --bundle --platform=node --format=cjs \
  --outfile=dist-server/main.js \
  --tsconfig=configs/tsconfig.json

echo '{"type":"commonjs"}' > dist-server/package.json

# 3. 上传前端 dist
printf "[3/5] 上传前端到服务器...\n"
tar czf - dist/ | ssh -i "$SSH_KEY" "$SERVER_USER@$SERVER_IP" \
  "mkdir -p $REMOTE_BASE/client && rm -rf $REMOTE_BASE/client/* && tar xzf - -C $REMOTE_BASE/client --strip-components=1"

# 4. 上传服务端
printf "[4/5] 上传服务端...\n"
tar czf - dist-server/ | ssh -i "$SSH_KEY" "$SERVER_USER@$SERVER_IP" \
  "mkdir -p $REMOTE_BASE/server && rm -rf $REMOTE_BASE/server/* && tar xzf - -C $REMOTE_BASE/server --strip-components=1"

# 4.1 重启服务端
printf "[4.1/5] 重启服务端...\n"
ssh -i "$SSH_KEY" "$SERVER_USER@$SERVER_IP" \
  "systemctl --user stop tankserver 2>/dev/null || true; systemctl --user reset-failed 2>/dev/null || true; pkill -f 'tsx src/apps/tank/server/main.ts' 2>/dev/null || true; pkill -f 'node main.js' 2>/dev/null || true"
ssh -i "$SSH_KEY" "$SERVER_USER@$SERVER_IP" \
  "systemd-run --user --unit=tankserver --service-type=simple --working-directory=$REMOTE_BASE/server /usr/bin/node $REMOTE_BASE/server/main.js"

# 5. 清理缓存并重启 Nginx（确保静态文件更新立即生效）
printf "[5/5] 清理缓存并重启 Nginx...\n"
ssh -i "$SSH_KEY" "$SERVER_USER@$SERVER_IP" "sudo rm -rf /var/cache/nginx/* 2>/dev/null; sudo systemctl restart nginx"

printf "\n=== 部署完成！访问 https://%s:%s/pages/tank.html ===\n" "$SERVER_IP" "$PORT"
