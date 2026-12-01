const header = document.querySelector(".header");

const observer = new IntersectionObserver(
  ([entry]) => {
    header.classList.toggle("scrolled", entry.intersectionRatio < 1);
  },
  { threshold: 1 },
);

observer.observe(header);
