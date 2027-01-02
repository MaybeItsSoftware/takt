// A stand-in for Google (spoken to as GitLab is): agrees to everything, as
// one made-up person.
import { createServer } from 'node:http';

const json = (response, body) => {
  response.writeHead(200, { 'Content-Type': 'application/json' });
  response.end(JSON.stringify(body));
};

createServer((request, response) => {
  const url = new URL(request.url, 'http://provider');
  if (url.pathname === '/oauth/authorize') {
    const back = new URL(url.searchParams.get('redirect_uri'));
    back.searchParams.set('code', 'yes');
    back.searchParams.set('state', url.searchParams.get('state'));
    response.writeHead(302, { Location: back.href }).end();
  } else if (url.pathname === '/oauth/token') {
    json(response, { access_token: 'token', token_type: 'bearer', expires_in: 3600 });
  } else if (url.pathname === '/api/v4/user') {
    json(response, {
      id: 1,
      name: 'Oauth Person',
      email: 'oauth@example.com',
      confirmed_at: '2026-01-01T00:00:00Z',
    });
  } else if (url.pathname === '/api/v4/user/emails') {
    json(response, []);
  } else {
    response.writeHead(404).end();
  }
}).listen(59997);
