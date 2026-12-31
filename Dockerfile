FROM node:24-slim
COPY npm /opt/kiskadee
RUN install -d -o node -g node /kiskadee /kiskadee/data
USER node
WORKDIR /kiskadee
VOLUME /kiskadee/data
EXPOSE 8787
CMD ["node", "--disable-warning=ExperimentalWarning", "/opt/kiskadee/server.js"]
