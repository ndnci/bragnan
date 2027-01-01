### Security
- **Fixed:** two flaws in the part that connects over SSH when you bring another assistant (russh, GHSA-m368-c43x-645j and GHSA-2g9f-8rqf-xc75). A server that
  means harm could fill the memory of Bragnan, and a server that changed its key in the middle of a connection was not refused.

<!-- No picture: nothing changes on the screen. -->
