FROM alpine:3.24
RUN apk add --no-cache openssh-server tmux bash procps \
    && ssh-keygen -A \
    && adduser -D -s /bin/bash dev \
    && sed -i 's/^dev:!/dev:*/' /etc/shadow \
    && mkdir /keys \
    && printf 'PasswordAuthentication no\nStrictModes no\nAuthorizedKeysFile /keys/authorized_keys\nPerSourcePenalties no\n' > /etc/ssh/sshd_config
EXPOSE 22
CMD ["/usr/sbin/sshd", "-D", "-e"]
